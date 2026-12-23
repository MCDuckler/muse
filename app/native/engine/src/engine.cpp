// WetOwl's booth engine. See we_engine.h for what it offers, and
// ~/.claude/plans/wetowl-native-engine.md for why it exists.
//
// Every deck is rendered in one callback off one sample clock, from records decoded
// whole into memory (16-bit, at the engine's rate). So two decks' tempos can be set
// in an exact ratio — nothing drifts — and where each is heard is known to the
// sample, so SYNC is one jump and a loop's end is a sample, not a timer.
//
// A deck plays through a *voice*: a read head on the record and, with key lock, a
// Rubber Band stretcher (R3, real-time), else a cubic resampler. A jump (a seek, SYNC
// putting the deck on the beat, a cue) starts a fresh voice at the new place and
// crossfades the two over a few milliseconds, so it is heard at once rather than
// after the stretcher's ~40 ms. A loop's wrap is done at the record, ahead of the
// stretcher, with the sound past the loop's end crossfaded into the sound after its
// start: the stretcher never learns a loop happened.
//
// Where a keylocked deck is *heard* comes from the voice's feed log: which record
// frames went in, at what rate. A rate takes effect, for the timing of what comes
// out, kShift input frames after it was set (measured: proto/rbtest.cpp, ±0.3 ms
// through tempo steps for R2 and R3 at 44.1/48 kHz).
#include "we_engine.h"
#include "dsp.h"
#include "fx.h"
#include "tap.h"

#include "rubberband/RubberBandStretcher.h"
#define MA_NO_DECODING
#define MA_NO_ENCODING
#define MA_NO_GENERATION
#define MA_NO_RESOURCE_MANAGER
#define MA_NO_NODE_GRAPH
#define MA_NO_ENGINE
#include "miniaudio.h"

#include <array>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

using RubberBand::RubberBandStretcher;

namespace we {

constexpr int kBlock = 256;           // the engine's own block, frames
constexpr int kChunkBits = 16;        // a source's memory comes in chunks of 64k frames
constexpr int64_t kChunk = 1 << kChunkBits;
constexpr double kSyncSnap = 0.015;   // a synced deck this far off its beat (s) is put there, not eased
constexpr double kRateMin = 0.25, kRateMax = 4.0;   // a deck's rate, and its bend, each
// The hand on the record: how closely the record follows it (a critically damped
// spring, this many Hz — it smooths a jog wheel's steps and a mouse's frames without
// lagging the hand by much: a steady pull is followed ~16 ms behind), how fast it may
// go (record seconds per second, either way), and how fast it comes back up to the
// deck's speed when let go, or runs down on a parked deck (seconds, a time constant).
constexpr double kHandHz = 20.0, kHandMax = 8.0, kSpinUp = 0.03, kRunDown = 0.02;
constexpr double kHandDcHz = 8.0;   // below this the hand's path is not heard (a held record)

// ------------------------------------------------------------------ sources
struct Source {
  int channels = 2;
  std::vector<int16_t*> chunks;       // the table is made once, long enough for hours
  std::atomic<int64_t> frames{0};
  std::atomic<bool> done{false};
  bool freed = false;                 // Dart let go; deleted once no deck plays it
  Source(int ch, int64_t maxFrames) : channels(ch) { chunks.assign((size_t)(maxFrames / kChunk + 2), nullptr); }
  ~Source() { for (auto* c : chunks) delete[] c; }
  inline const int16_t* frame(int64_t f) const {
    return chunks[(size_t)(f >> kChunkBits)] + (f & (kChunk - 1)) * channels;
  }
};

// ------------------------------------------------------------------ a small ring
template <typename T, int N>
struct Ring {
  std::array<T, N> v;
  int head = 0, count = 0;
  void clear() { head = count = 0; }
  T& operator[](int i) { return v[(head + i) % N]; }
  T& back() { return (*this)[count - 1]; }
  void push(const T& x) {
    if (count == N) { head = (head + 1) % N; count--; }  // the oldest is long past by now
    v[(head + count) % N] = x; count++;
  }
  void pop_front() { head = (head + 1) % N; count--; }
  void pop_back() { count--; }
};

// ------------------------------------------------------------------ decks
struct Slot {
  Source* src = nullptr;
  Ramp gain, pair[3];
};

struct Deck;

// A run of record frames fed in one go: input index → record frame.
struct Feed { double in, at; };
// An effective rate from an input index on, with the output time it begins at.
struct Mark { double in, ratio, out; };

struct Voice {
  bool used = false, keylock = true;
  std::unique_ptr<RubberBandStretcher> rb;
  bool faster = false;      // rb is Rubber Band's lighter engine (R2), not R3
  double head = 0;          // the record frame read next
  double ratio = 1;         // record frames per output frame, as last set
  double pitch = 1;
  // keylock bookkeeping
  double fed = 0;           // real input frames given to the stretcher
  int64_t out = 0;          // frames taken out, the trimmed start included
  int64_t delay = 0, trim = 0;
  Ring<Feed, 2048> feeds;
  Ring<Mark, 2048> marks;
  int markAt = 0;           // the mark the ear is in
  // the crossfade
  Ramp weight;
  bool dying = false;
  // a loop's seam: the old path (head + ghostBy) faded out over ghostLen frames
  int ghostLeft = 0, ghostLen = 0;
  double ghostBy = 0;
  double lastHeard = 0;
};

struct Deck {
  int index = 0;
  std::array<Slot, WE_SOURCES> slots;
  Voice voices[2];
  int active = 0;
  bool playing = false, keylock = true;
  // Told to play and its record not in that far yet (still being decoded, or fetched):
  // parked until enough of it is, then on from there. It counts as playing meanwhile.
  bool starved = false;
  double rate = 1, bend = 1, trim = 1, pitch = 1;
  double head = 0;           // where it is when parked
  // loop, in record frames
  bool looping = false;
  double loopA = 0, loopB = 0;
  // grid
  std::vector<double>* beats = nullptr;   // record seconds
  int barOne = 0;
  // sync
  int master = -1, every = 1;
  double offset = 0;         // seconds of its own record ahead of the master's beat
  double fold = 1;           // its beats per master beat
  double octave = 1;         // on top of the fold: half (0.5) or double (2) the beat it locks to
  bool snapPending = false;
  double phaseError = 0;
  // a start in step, when the master is heard at startAt
  int startMaster = -1;
  double startAt = 0;
  bool startWaiting = false;
  bool alignOnce = false;
  int ended = 0;
  // the brake
  bool braking = false;
  double brakeLeft = 0, brakeTotal = 0;
  // A hand on the record: 0 none, 1 on it, 2 let go (spinning back up to the deck's
  // speed, or running down on a parked deck). Meanwhile the record is read by its own
  // head (no stretcher: its pitch is its speed), the voices faded out; back up to
  // speed, a voice takes over from where it is, crossfaded.
  int hand = 0;
  bool handLive = false;     // the hand's head is heard (it fades out after the hand-off)
  double hHead = 0;          // the record frame it reads next
  double hVel = 0;           // record frames per output frame (backwards negative)
  double hTarget = 0;        // where the hand has put the record, frames
  Ramp hWeight;
  double hX[2] = {0, 0}, hY[2] = {0, 0};   // its DC blocker: a record held still is silent
  // SLIP: while a hand or a loop holds the record (bits 1, 2 of `slipping`), where it would
  // be had nothing held it runs on; let go, the record goes on from there
  bool slip = false;
  int slipping = 0;
  double slipHead = 0;
  // sound
  Ramp level;
  Bands bands;
  Filter filter;
  ColorFx color;       // the channel's SOUND COLOR FX (FILTER is `filter`, as ever)
  Echo echo;
  float gateDepth = 0;
  double gatePeriod = 0, gateOrigin = 0;
  float peakL = 0, peakR = 0;
  int64_t moves = 0;
  double heardNow = 0;       // the record frame heard at this block's start
  float buf[kBlock * 2];
  // The headphones (PFL): the deck's sound before its fader, at this gain (0: not cued),
  // and whether cueBuf holds this block's.
  Ramp cue;
  float cueBuf[kBlock * 2];
  bool cueHeard = false;
};

enum CmdKind {
  kSource, kSourceGain, kPlay, kSeek, kRate, kBend, kKeylock, kShift, kBeats, kSync, kBarOne, kStart,
  kLoop, kLoopBeats, kLevel, kEq, kFilter, kGate, kEcho, kBrake, kMaster, kMasterEq, kFreeSource, kSyncOffset, kAlign, kSyncOctave,
  kPadPlay, kPadStop, kPadGain, kPadsLevel, kScratch, kScratchBy, kCue, kCueMix,
  kBeatFx, kReleaseFx, kColorFx, kSlip, kSlipLoop
};

// ------------------------------------------------------------------ pads (the board)
// A short sound over the decks: a source played once or round from `from` to `to`
// (frames; to <= from: its end), waiting until `at` is heard.
struct Pad {
  Source* src = nullptr;
  bool on = false, loop = false, waiting = false, stopping = false;
  double at = 0;
  int64_t pos = 0, from = 0, to = 0;
  Ramp gain, fade;
};
struct Cmd {
  CmdKind kind;
  int deck = 0, i0 = 0, i1 = 0, i2 = 0;
  double d0 = 0, d1 = 0, d2 = 0, d3 = 0;
  float f0 = 0, f1 = 0, f2 = 0, f3 = 0;
  std::vector<double>* beats = nullptr;
};

struct State {
  std::atomic<uint32_t> seq{0};
  we_deck_state s{};
};

// ------------------------------------------------------------------ the tap
// What is heard, measured (tap.h): every deck's output and the master's, as
// mono, copied by the audio thread into a ring (a copy and nothing more), measured
// by a thread of its own, the rows kept for Dart and the stage to read. On while
// someone asks for features, off ten seconds after the last ask.
constexpr int kBuses = WE_DECKS + 1;            // the decks, then the master
constexpr int kTapBits = 16;
constexpr int64_t kTap = 1 << kTapBits;         // frames of each bus kept: 1.4 s at 48 kHz
constexpr int kRows = 1024;                     // rows kept per bus: 5.5 s
constexpr int kBlockTimes = 1024;

struct RowSlot {
  std::atomic<uint32_t> seq{0};
  FeatureRow r;
};

// A block written to the tap: its first frame and when that frame is heard.
struct BlockTime {
  std::atomic<int64_t> frame{0};
  std::atomic<double> at{0};
};

struct Tap {
  std::array<std::vector<float>, kBuses> ring;
  std::atomic<int64_t> written{0};               // frames written to every bus
  std::array<BlockTime, kBlockTimes> blocks;
  std::atomic<int64_t> blockCount{0};
  std::atomic<double> asked{-1e9};               // we_now() of the last ask
  bool wasOn = false;                            // the audio thread's own
  // the measuring side
  std::array<Analyzer, kBuses> analyzers;
  int64_t read = 0;
  int64_t origin = 0;                            // the tap frame the analyzers started at
  int64_t blockAt = 0;                           // the block the measuring is in
  std::array<std::array<RowSlot, kRows>, kBuses> rows;
  std::array<std::atomic<int64_t>, kBuses> rowCount{};
  std::thread thread;
  std::atomic<bool> running{false};
  std::atomic<int64_t> restart{0};               // bumped by the audio thread on a gap
  int64_t restartSeen = 0;
};

// The headphones on a second sound card: the main callback writes, the card's own reads.
// Two clocks drift apart; the reader reads a hair faster or slower (linear interpolation,
// ±0.3 % at most) to keep the ring near `target` frames full.
struct CueRing {
  static constexpr int64_t kCap = 1 << 15;     // frames
  std::vector<float> buf = std::vector<float>((size_t)kCap * 2, 0.f);
  std::atomic<int64_t> w{0};
  // the reader's own
  double r = 0, ratio = 1;
  int64_t target = 2048;
  bool primed = false;
  std::atomic<int64_t> gaps{0};
  void write(const float* lr, int n) {
    const int64_t at = w.load(std::memory_order_relaxed);
    for (int k = 0; k < n; k++) {
      const size_t i = (size_t)((at + k) & (kCap - 1)) * 2;
      buf[i] = lr[k * 2]; buf[i + 1] = lr[k * 2 + 1];
    }
    w.store(at + n, std::memory_order_release);
  }
  // n frames into out (stereo pairs `stride` floats apart, the first at `at`).
  void read(float* out, int n, int stride, int at) {
    const int64_t wr = w.load(std::memory_order_acquire);
    double fill = (double)wr - r;
    if (!primed) {
      if (fill < (double)target) return;
      r = (double)(wr - target); ratio = 1; primed = true; fill = (double)target;
    }
    if (fill < n * 1.01 + 2 || fill > (double)(kCap - 4096)) { primed = false; gaps.fetch_add(1); return; }
    const double want = 1 + std::clamp((fill - (double)target) / (double)target * 0.004, -0.003, 0.003);
    ratio += (want - ratio) * 0.05;
    for (int k = 0; k < n; k++) {
      const int64_t i = (int64_t)r;
      const float f = (float)(r - (double)i);
      const size_t a = (size_t)(i & (kCap - 1)) * 2, b = (size_t)((i + 1) & (kCap - 1)) * 2;
      out[k * stride + at] = buf[a] + (buf[b] - buf[a]) * f;
      out[k * stride + at + 1] = buf[a + 1] + (buf[b + 1] - buf[a + 1]) * f;
      r += ratio;
    }
  }
};

struct Engine {
  // The sound device's own context: its thread asked for the realtime scheduler
  // (SCHED_FIFO on Linux, where the audio group's rtprio limit allows it; miniaudio
  // falls back to a normal thread where it does not), so a split or a build on the
  // same machine cannot hold the callback up. WETOWL_ENGINE_RT=0 leaves it a normal
  // thread.
  ma_context ctx{};
  bool hasCtx = false;
  int rate = 48000;
  bool device = false;
  ma_device dev{};
  double latency = 0;
  std::atomic<int64_t> rendered{0};
  std::chrono::steady_clock::time_point t0 = std::chrono::steady_clock::now();
  std::array<Deck, WE_DECKS> decks;
  std::array<Pad, WE_PADS> pads;
  Ramp padsLevel;
  float padBuf[kBlock * 2];
  std::atomic<int32_t> starved[WE_DECKS]{};   // a deck waiting for its record to come in
  std::atomic<double> pace[WE_DECKS]{};       // and the speed it goes on at
  std::atomic<int32_t> padOn[WE_PADS]{};
  std::atomic<double> padPos[WE_PADS]{};
  Ramp master;
  Limiter limiter;
  MasterEq meq;          // the listener's equalizer, before the limiter
  // rekordbox's BEAT FX: two units, each on a deck (0, 1) or the master (-1), in time with
  // a deck's beat (`fxTempo`) or a tapped tempo (`fxBpm` > 0); each with its RELEASE FX
  BeatFx fx[2];
  ReleaseFx release[2];
  // REC: the master as heard (after its limiter) into a ring the caller drains to a file
  std::vector<float> recRing;
  std::atomic<int64_t> recWritten{0}, recRead{0};
  std::atomic<bool> recOn{false};
  std::atomic<int64_t> recDropped{0};
  int fxTarget[2] = {0, 1}, fxTempo[2] = {0, 1};
  double fxBpm[2] = {0, 0};
  double fxPos[2] = {0, 0};   // beats counted where no deck gives them (a tapped tempo)
  // commands, from Dart to the audio thread
  std::mutex cmdLock;
  std::vector<Cmd> cmds, taking;
  // sources
  std::mutex srcLock;
  std::vector<Source*> sources{nullptr};
  // what the audio thread is done with, freed on Dart's thread
  std::mutex retireLock;
  std::vector<std::vector<double>*> retiredBeats;
  std::vector<Source*> retiredSources;
  std::vector<int> pendingFree;  // source ids Dart freed, checked by the audio thread
  std::array<State, WE_DECKS> states;
  std::atomic<float> peaks[WE_DECKS][2];
  int64_t shift = 2048;
  bool split = false;   // WETOWL_ENGINE_SPLIT: deck A alone on the left, B on the right (the probe)
  std::vector<float> scratchL, scratchR, scratchOut;
  // The audio thread's load: how long a callback took against the time it had (an
  // average over about a second, the worst since Dart last asked), and the callbacks
  // that took longer than that (each one heard as a gap). Keylocked decks run on
  // Rubber Band's finer engine (R3) until the load says the machine cannot carry it,
  // then on its faster one (R2), for the rest of the run.
  int period = 0;
  std::atomic<float> loadAvg{0}, loadWorst{0};
  std::atomic<int64_t> late{0};
  double lateScore = 0;
  std::atomic<bool> faster{false};
  bool stretchPinned = false;   // WETOWL_ENGINE_STRETCH said which: never switched
  bool revoice = false;
  float* outScratch[2];
  float tmp[kBlock * 2];
  float trimBuf[8192 * 2];
  Tap tap;
  float tapMono[kBuses][kBlock];
  // ---- the headphones (the cue bus) and where the sound goes
  // Rendered while some output takes it (or an offline render asks): the cued decks
  // before their faders, blended with the master by cueMix (0 the cued decks alone, 1 the
  // master alone), at cueLevel, through a limiter of its own.
  std::atomic<bool> cueWanted{false};
  Ramp cueMix, cueLevel;
  Limiter cueLimiter;
  // The main device's channels, the master's first, the headphones' first on the same
  // device (-1: not on it), the two as mono halves of one stereo pair (split).
  int outCh = 2, masterCh = 0, cueCh = -1;
  bool splitCue = false;
  std::vector<float> mixBuf, cueAll;   // a callback's master and headphones, stereo
  // A second sound card for the headphones: fed through a ring, read at its own pace
  // (cueCallback), which leans its speed by a hair to keep the ring as full as it wants.
  ma_device cueDev{};
  bool hasCueDev = false;
  int cueDevCh = 2, cueDevAt = 0;
  CueRing ring;
  std::atomic<int32_t> lost{0}, cueLost{0};
  std::atomic<bool> rerouting{false};
  bool devOpen = false;   // the main device: open (a failed reroute can leave none)
};

Engine* E = nullptr;
std::string lastError;

double now() {
  if (!E) return 0;
  if (!E->device) return (double)E->rendered.load() / E->rate;
  return std::chrono::duration<double>(std::chrono::steady_clock::now() - E->t0).count();
}

// ------------------------------------------------------------------ the grid
double beatIndexAt(const Deck& d, double sec) {
  const auto* b = d.beats;
  if (!b || b->size() < 2) return 0;
  const auto& v = *b;
  if (sec <= v[0]) return (sec - v[0]) / (v[1] - v[0]);
  if (sec >= v.back()) return (double)(v.size() - 1) + (sec - v.back()) / (v.back() - v[v.size() - 2]);
  size_t lo = 0, hi = v.size() - 1;
  while (hi - lo > 1) { size_t m = (lo + hi) / 2; if (v[m] <= sec) lo = m; else hi = m; }
  return (double)lo + (sec - v[lo]) / (v[lo + 1] - v[lo]);
}

double beatTime(const Deck& d, double idx) {
  const auto& v = *d.beats;
  const double n = (double)v.size();
  if (idx <= 0) return v[0] + idx * (v[1] - v[0]);
  if (idx >= n - 1) return v.back() + (idx - (n - 1)) * (v.back() - v[v.size() - 2]);
  size_t i = (size_t)idx;
  return v[i] + (idx - (double)i) * (v[i + 1] - v[i]);
}

// The beat's length around sec: the mean of the eight either side, so a wobbly
// analysis beat does not wobble a tempo.
double periodAt(const Deck& d, double sec) {
  const auto* b = d.beats;
  if (!b || b->size() < 2) return 0.5;
  const auto& v = *b;
  long i = (long)beatIndexAt(d, sec);
  long lo = std::clamp(i - 8, 0L, (long)v.size() - 2), hi = std::clamp(i + 8, lo + 1, (long)v.size() - 1);
  return (v[(size_t)hi] - v[(size_t)lo]) / (double)(hi - lo);
}

bool hasGrid(const Deck& d) { return d.beats && d.beats->size() >= 2; }

// ------------------------------------------------------------------ reading the record
inline void frameAt(Deck& d, int64_t f, float& l, float& r) {
  l = r = 0;
  for (auto& s : d.slots) {
    Source* src = s.src;
    if (!src || f < 0) continue;
    if (f >= src->frames.load(std::memory_order_acquire)) continue;
    const float g = s.gain.now;
    if (g <= 0.f) continue;
    const int16_t* p = src->frame(f);
    if (src->channels == 2) {
      l += g * p[0] * (1.f / 32768); r += g * p[1] * (1.f / 32768);
    } else if (src->channels >= 6) {
      const float a = s.pair[0].now, b = s.pair[1].now, c = s.pair[2].now;
      l += g * (a * p[0] + b * p[2] + c * p[4]) * (1.f / 32768);
      r += g * (a * p[1] + b * p[3] + c * p[5]) * (1.f / 32768);
    } else {
      l += g * p[0] * (1.f / 32768); r += g * p[0] * (1.f / 32768);
    }
  }
}

// The record at a fractional frame: cubic (Catmull-Rom) between frames.
inline void readAt(Deck& d, double pos, float& l, float& r) {
  const int64_t i = (int64_t)std::floor(pos);
  const float t = (float)(pos - (double)i);
  if (t < 1e-6f) { frameAt(d, i, l, r); return; }
  float l0, r0, l1, r1, l2, r2, l3, r3;
  frameAt(d, i - 1, l0, r0); frameAt(d, i, l1, r1); frameAt(d, i + 1, l2, r2); frameAt(d, i + 2, l3, r3);
  auto cr = [t](float a, float b, float c, float e) {
    return b + 0.5f * t * (c - a + t * (2.f * a - 5.f * b + 4.f * c - e + t * (3.f * (b - c) + e - a)));
  };
  l = cr(l0, l1, l2, l3); r = cr(r0, r1, r2, r3);
}

// One frame of a voice's path through the record, the loop's seam crossfaded.
inline void voiceFrame(Deck& d, Voice& v, float& l, float& r) {
  readAt(d, v.head, l, r);
  if (v.ghostLeft > 0) {
    float gl, gr;
    readAt(d, v.head + v.ghostBy, gl, gr);
    const float w = (float)v.ghostLeft / (float)v.ghostLen;  // the old path's share
    l = l * (1 - w) + gl * w; r = r * (1 - w) + gr * w;
    v.ghostLeft--;
  }
}

// The voice's head moved on by step, round the loop where there is one.
inline void advance(Deck& d, Voice& v, double step) {
  v.head += step;
  if (d.looping && v.head >= d.loopB && d.loopB > d.loopA) {
    const double len = d.loopB - d.loopA;
    while (v.head >= d.loopB) v.head -= len;
    v.ghostBy = len;
    v.ghostLen = std::max(16, std::min((int)(E->rate * 0.003), (int)(len / 4)));
    v.ghostLeft = v.ghostLen;
    d.moves++;
  }
}

// Gains slide per frame of the record read.
inline void stepGains(Deck& d) {
  for (auto& s : d.slots) { if (!s.src) continue; s.gain.next(); s.pair[0].next(); s.pair[1].next(); s.pair[2].next(); }
}

// ------------------------------------------------------------------ voices
// What a stretcher is ever asked for: the rate and the bend at their ends, and never
// a NaN (Rubber Band R3 reads out of bounds far past these).
inline double stretchable(double ratio) {
  return std::isfinite(ratio) ? std::clamp(ratio, kRateMin * kRateMin, kRateMax * kRateMax) : 1.0;
}

void voiceStart(Deck& d, Voice& v, double at, bool keylock, double ratio) {
  if (keylock) ratio = stretchable(ratio);
  v.used = true; v.dying = false;
  v.keylock = keylock; v.head = at; v.ratio = ratio;
  v.ghostLeft = 0; v.lastHeard = at;
  if (keylock) {
    const bool faster = E->faster.load();
    if (!v.rb || v.faster != faster) {
      const auto o = RubberBandStretcher::OptionProcessRealTime |
                     (faster ? RubberBandStretcher::OptionEngineFaster | RubberBandStretcher::OptionWindowShort : RubberBandStretcher::OptionEngineFiner) |
                     RubberBandStretcher::OptionPitchHighConsistency | RubberBandStretcher::OptionChannelsTogether;
      v.rb.reset(new RubberBandStretcher((size_t)E->rate, 2, o, 1.0, 1.0));
      v.rb->setMaxProcessSize(4096);
      v.faster = faster;
    }
    v.rb->reset();
    v.rb->setTimeRatio(1.0 / ratio);
    v.rb->setPitchScale(d.pitch);
    v.pitch = d.pitch;
    const size_t pad = v.rb->getPreferredStartPad();
    static float zeros[8192] = {0};
    size_t left = pad;
    while (left > 0) {
      const size_t n = std::min<size_t>(left, 4096);
      const float* z[2] = {zeros, zeros};
      v.rb->process(z, n, false);
      left -= n;
    }
    v.delay = v.trim = (int64_t)v.rb->getStartDelay();
    v.fed = 0; v.out = 0;
    v.feeds.clear(); v.marks.clear(); v.markAt = 0;
    v.feeds.push({0, at});
    v.marks.push({0, ratio, 0});
  }
}

// Where the voice's next output frame is heard: the record frame.
double voiceHeard(Voice& v) {
  if (!v.keylock) return v.head;
  const double t = (double)(v.out - v.delay);   // output time of the real input emerging next
  if (t <= 0) return v.feeds.count ? v.feeds[0].at : v.head;
  // the mark the ear is in
  while (v.markAt + 1 < v.marks.count && v.marks[v.markAt + 1].out <= t) v.markAt++;
  const Mark& m = v.marks[v.markAt];
  const double in = m.in + (t - m.out) * m.ratio;
  // the feed it came from
  int fi = 0;
  for (int i = v.feeds.count - 1; i >= 0; i--) if (v.feeds[i].in <= in) { fi = i; break; }
  const Feed& f = v.feeds[fi];
  // drop what the ear has passed (keep one before)
  while (v.markAt > 1) { v.marks.pop_front(); v.markAt--; }
  while (fi > 1) { v.feeds.pop_front(); fi--; }
  return f.at + (in - f.in);
}

// A keylocked voice's rate: the stretcher told now, the timing of the frames fed from
// here on reckoned with it kShift frames back.
void voiceRatio(Voice& v, double ratio) {
  if (v.keylock) ratio = stretchable(ratio);
  if (ratio == v.ratio && v.marks.count) return;
  v.ratio = ratio;
  if (!v.keylock) return;
  v.rb->setTimeRatio(1.0 / ratio);
  // The ear's own input index, below which the past is fixed.
  const double t = (double)(v.out - v.delay);
  const Mark& cur = v.marks[v.markAt];
  const double heardIn = t <= 0 ? 0 : cur.in + (t - cur.out) * cur.ratio;
  double at = std::max(heardIn, v.fed - (double)E->shift);
  while (v.marks.count > 1 && v.marks.back().in >= at && v.marks.count - 1 > v.markAt) v.marks.pop_back();
  Mark& last = v.marks.back();
  if (at <= last.in) { last.ratio = ratio; return; }
  v.marks.push({at, ratio, last.out + (at - last.in) / last.ratio});
}

// n frames of a voice into out (added, at its weight), from frame `from` of the block.
void voiceRender(Deck& d, Voice& v, float* out, int from, int n) {
  if (!v.keylock) {
    for (int k = from; k < n; k++) {
      float l, r;
      voiceFrame(d, v, l, r);
      advance(d, v, v.ratio);
      stepGains(d);
      const float w = v.weight.next();
      out[k * 2] += l * w; out[k * 2 + 1] += r * w;
    }
    return;
  }
  if (d.pitch != v.pitch) { v.rb->setPitchScale(d.pitch); v.pitch = d.pitch; }
  const int want = n - from;
  auto& inL = E->scratchL; auto& inR = E->scratchR;
  while ((int64_t)v.rb->available() < want + v.trim) {
    size_t need = v.rb->getSamplesRequired();
    if (need == 0) need = 256;
    need = std::min<size_t>(need, 4096);
    for (size_t i = 0; i < need; i++) {
      const double before = v.head;
      float l, r;
      voiceFrame(d, v, l, r);
      advance(d, v, 1.0);
      stepGains(d);
      inL[i] = l; inR[i] = r;
      if (v.head != before + 1.0) v.feeds.push({v.fed + (double)i + 1, v.head});  // a loop's wrap
    }
    const float* in[2] = {inL.data(), inR.data()};
    v.rb->process(in, need, false);
    v.fed += (double)need;
  }
  // the start's delay, thrown away
  while (v.trim > 0) {
    const size_t k = (size_t)std::min<int64_t>(v.trim, 8192);
    float* o[2] = {E->trimBuf, E->trimBuf + 8192};
    const size_t got = v.rb->retrieve(o, k);
    v.trim -= (int64_t)got; v.out += (int64_t)got;
    if (got == 0) break;
  }
  float* o[2] = {inL.data(), inR.data()};
  const size_t got = v.rb->retrieve(o, (size_t)want);
  v.out += (int64_t)got;
  for (size_t i = 0; i < got; i++) {
    const float w = v.weight.next();
    out[(from + (int)i) * 2] += inL[i] * w;
    out[(from + (int)i) * 2 + 1] += inR[i] * w;
  }
}

// ------------------------------------------------------------------ deck moves
double effRate(const Deck& d) { return d.rate * d.bend * d.trim * (d.braking ? 1.0 : 1.0); }

Voice& activeVoice(Deck& d) { return d.voices[d.active]; }

double heardOf(Deck& d) {
  if (d.hand) return d.hHead;
  Voice& v = activeVoice(d);
  if (!d.playing || !v.used) return d.head;
  return voiceHeard(v);
}

// Puts a playing deck at record frame `at` at once: a new voice there, the old one
// faded out over 4 ms.
void jump(Deck& d, double at, int fadeFrames = -1) {
  d.moves++;
  // under the hand: the record is where it is put (a cue, a seek), the hand there too
  if (d.hand) { d.hHead = d.hTarget = at; return; }
  if (!d.playing) { d.head = at; return; }
  if (fadeFrames < 0) fadeFrames = (int)(E->rate * 0.004);
  Voice& old = activeVoice(d);
  d.active ^= 1;
  Voice& v = activeVoice(d);
  voiceStart(d, v, at, d.keylock && !d.braking, effRate(d));
  v.weight.now = 0; v.weight.set(1, fadeFrames);
  if (old.used) { old.dying = true; old.weight.set(0, fadeFrames); }
}

void play(Deck& d, bool on, int fromFrame = 0) {
  if (on) d.starved = false;
  if (on == d.playing) return;
  // the motor under the hand: what it does is heard once the hand lets go
  if (d.hand) { d.playing = on; return; }
  if (on) {
    d.playing = true;
    Voice& v = activeVoice(d);
    voiceStart(d, v, d.head, d.keylock, effRate(d));
    v.weight.now = 0; v.weight.set(1, (int)(E->rate * 0.002));
    (void)fromFrame;
  } else {
    // Parked where it was heard, not where the stretcher had read to.
    d.head = heardOf(d);
    for (auto& v : d.voices) { if (v.used) { v.dying = true; v.weight.set(0, (int)(E->rate * 0.003)); } }
    d.playing = false;
  }
}

double secToFrame(double s) { return s * E->rate; }
double frameToSec(double f) { return f / E->rate; }

// ------------------------------------------------------------------ sync
// The fold: the follower's beats per master beat, a power of two that puts its rate
// within half/double of its own tempo.
double foldFor(double base) {
  double q = 1;
  while (base * q < M_SQRT1_2) q *= 2;
  while (base * q > M_SQRT2) q /= 2;
  return q;
}

// The follower's error, seconds of its own record (+: it should move on), and the
// rate it should run at, from both decks heard now.
bool syncError(Deck& f, Deck& m, double& errSec, double& rateFor, bool refold) {
  if (!hasGrid(f) || !hasGrid(m)) return false;
  const double hm = frameToSec(m.heardNow), hf = frameToSec(f.heardNow);
  const double pm = periodAt(m, hm), pf = periodAt(f, hf);
  const double masterBeatsPerSec = effRate(m) / pm;
  const double base = masterBeatsPerSec * pf;
  if (refold) f.fold = foldFor(base) * f.octave;
  rateFor = base * f.fold;
  const double q = f.fold;
  const double phm = beatIndexAt(m, hm) - m.barOne, phf = beatIndexAt(f, hf) - f.barOne - f.offset / pf;
  // In master beats, wrapped at what may be lined up: every beats, a slower
  // follower's beat being two of the master's.
  double errM = phf / q - phm;
  const double mod = (double)std::max(1, f.every) * std::max(1.0, 1.0 / q);
  errM = std::fmod(errM, mod);
  if (errM > mod / 2) errM -= mod;
  if (errM < -mod / 2) errM += mod;
  errSec = -errM * q * pf;  // follower ahead (errM > 0) → move back
  return true;
}

void syncBlock(Deck& f) {
  if (f.master < 0 || f.master == f.index) return;
  Deck& m = E->decks[f.master];
  // A brake is the master's alone: followed, a keylocked follower would be stretched
  // to a fiftieth of its speed.
  if (m.braking) return;
  double err = 0, rateFor = f.rate;
  if (!syncError(f, m, err, rateFor, false)) return;
  f.phaseError = -err;
  // The tempo, always: a master's fader carries the follower in the same block.
  f.rate = std::clamp(rateFor, kRateMin, kRateMax);
  if (!f.playing || !m.playing) { f.trim = 1; return; }
  if (f.hand) {
    // A hand on the record: the place it leaves the deck in is kept (as the jog's).
    f.offset -= err;
    f.trim = 1;
    return;
  }
  if (f.snapPending) {
    f.snapPending = false;
    if (std::fabs(err) > 0.0002) jump(f, f.heardNow + secToFrame(err));
    f.trim = 1;
    return;
  }
  if (f.bend != 1.0) {
    // A hand on the jog: the place it leaves the deck in is kept.
    f.offset -= err;
    f.trim = 1;
    return;
  }
  // Whole beats off (the master jumped a beat or a bar on: a hot cue, a beat jump, a loop
  // let go): taken as the new place. Walked back to at a hair of rate, as it was, the
  // follower went through every place between, out of beat, for minutes (a beat at
  // 0.3 %: nearly three). A beat is the master's, or the follower's where it is slower.
  {
    const double unit = periodAt(f, frameToSec(f.heardNow)) * std::max(f.fold, 1.0);
    const double whole = unit > 0 ? std::round(err / unit) : 0.0;
    if (whole != 0) { f.offset -= whole * unit; err -= whole * unit; }
  }
  // In a loop of its own (a roll): the tempo only, its place the loop's.
  if (f.looping) { f.trim = 1; return; }
  // A part of a beat off, more than an ear lets by (the master moved unquantized): put
  // there at once, unless the master is under a hand (scratched, it comes back).
  if (std::fabs(err) > kSyncSnap && !m.hand) {
    jump(f, f.heardNow + secToFrame(err));
    f.trim = 1;
    return;
  }
  // Held: a hair of rate, a second's time constant, nothing inside a fifth of a
  // millisecond. An exact ratio leaves it next to nothing to do.
  if (std::fabs(err) < 0.0002) { f.trim = 1; return; }
  f.trim = 1 + std::clamp(err / 1.0, -0.003, 0.003);
}

// Where the follower's beat matching the master's now is, nearest `near`: frames.
double inStepNear(Deck& f, Deck& m, double near) {
  const double hm = frameToSec(m.heardNow);
  const double pm = periodAt(m, hm), pf = periodAt(f, frameToSec(near));
  f.fold = foldFor(effRate(m) / pm * pf) * f.octave;
  const double q = f.fold;
  const double want = q * (beatIndexAt(m, hm) - m.barOne) + f.barOne + f.offset / pf;
  const double mod = (double)std::max(1, f.every) * std::max(1.0, q);  // in follower beats
  const double at = beatIndexAt(f, frameToSec(near));
  const double k = std::round((at - want) / mod);
  return secToFrame(beatTime(f, want + k * mod));
}

// Where the follower's beat matching the master's beat at master time `masterSec`
// is, nearest `near` (frames): for a start at a moment still to come.
double inStepAt(Deck& f, Deck& m, double masterSec, double near) {
  const double pm = periodAt(m, masterSec), pf = periodAt(f, frameToSec(near));
  f.fold = foldFor(effRate(m) / pm * pf) * f.octave;
  const double q = f.fold;
  const double want = q * (beatIndexAt(m, masterSec) - m.barOne) + f.barOne + f.offset / pf;
  const double mod = (double)std::max(1, f.every) * std::max(1.0, q);
  const double at = beatIndexAt(f, frameToSec(near));
  const double k = std::round((at - want) / mod);
  return secToFrame(beatTime(f, want + k * mod));
}

// ------------------------------------------------------------------ the hand on the record
// The decoded length of what the deck plays, frames.
double deckLength(const Deck& d) {
  int64_t len = 0;
  for (auto& sl : d.slots) if (sl.src) len = std::max(len, sl.src->frames.load(std::memory_order_acquire));
  return (double)len;
}

// A hand on the record, or let go.
void slipRelease(Deck& d, int bit);

void handOn(Deck& d, bool on) {
  const int fade = (int)(E->rate * 0.003);
  if (!on) {
    if (d.hand == 1) d.hand = 2;
    slipRelease(d, 1);
    return;
  }
  if (d.slip && d.playing && !(d.slipping & 1)) {
    if (!d.slipping) d.slipHead = heardOf(d);
    d.slipping |= 1;
  }
  if (d.hand == 1) return;
  if (d.hand == 0) {
    // from where it is heard (or the hand's head, still fading from the last time), at
    // the speed it goes: the hand slows it from there
    if (!d.handLive) {
      d.hHead = heardOf(d);
      d.hVel = d.playing ? effRate(d) : 0.0;
      d.hWeight.now = 0;
      d.hX[0] = d.hX[1] = d.hY[0] = d.hY[1] = 0;
    }
    // a brake under way was going to stop it: the hand stops it instead
    if (d.braking) { d.braking = false; d.bend = 1; d.playing = false; }
    for (auto& v : d.voices) if (v.used) { v.dying = true; v.weight.set(0, fade); }
    d.hWeight.set(1, fade);
    d.moves++;
  }
  // (grabbed again while spinning back up: the same head, from the speed it has)
  d.hTarget = d.hHead;
  d.hand = 1;
  d.handLive = true;
}

// A hold let go of (`bit` 1 the hand, 2 a loop): the last one gone, the record on from
// where SLIP kept it (a hand spinning back up: from there).
void slipRelease(Deck& d, int bit) {
  if (!(d.slipping & bit)) return;
  d.slipping &= ~bit;
  if (!d.slipping && d.slip && d.playing) jump(d, d.slipHead);
}

// Up to speed after the hand let go: a voice goes on from where the record is, the
// hand's head faded out under it.
void handOff(Deck& d) {
  const int fade = (int)(E->rate * 0.004);
  d.hand = 0;
  Voice* v = &activeVoice(d);
  if (v->used) { d.active ^= 1; v = &activeVoice(d); }
  voiceStart(d, *v, d.hHead, d.keylock, effRate(d));
  v->weight.now = 0; v->weight.set(1, fade);
  d.hWeight.set(0, fade);
  d.moves++;
}

// n frames of the hand's head into the deck's buffer (added, at its weight): under the
// hand the record follows it on a critically damped spring; let go, it comes up to the
// deck's speed (or runs down, parked); handed off, it keeps in step with the voice.
void renderHand(Deck& d, int n) {
  const double w = 2 * kPi * kHandHz / E->rate;
  const double up = 1.0 - std::exp(-1.0 / (kSpinUp * E->rate));
  const double down = 1.0 - std::exp(-1.0 / (kRunDown * E->rate));
  const double len = deckLength(d);
  const bool alone = !d.voices[0].used && !d.voices[1].used;
  const double dc = 1.0 - 2 * kPi * kHandDcHz / E->rate;
  for (int k = 0; k < n; k++) {
    if (d.hand == 1) d.hVel += w * w * (d.hTarget - d.hHead) - 2 * w * d.hVel;
    else if (d.playing) d.hVel += (effRate(d) - d.hVel) * (d.hand == 2 ? up : 1.0);
    else d.hVel -= d.hVel * down;
    d.hVel = std::clamp(d.hVel, -kHandMax, kHandMax);
    float l, r;
    readAt(d, d.hHead, l, r);
    if (alone) stepGains(d);
    // the stylus still: no sound, however far from nothing the groove is there
    const double yl = l - d.hX[0] + dc * d.hY[0], yr = r - d.hX[1] + dc * d.hY[1];
    d.hX[0] = l; d.hX[1] = r; d.hY[0] = yl; d.hY[1] = yr;
    l = (float)yl; r = (float)yr;
    const float g = d.hWeight.next();
    d.buf[k * 2] += l * g; d.buf[k * 2 + 1] += r * g;
    d.hHead += d.hVel;
    if (d.hHead < 0) { d.hHead = 0; d.hVel = std::max(0.0, d.hVel); }
    else if (len > 0 && d.hHead > len) { d.hHead = len; d.hVel = std::min(0.0, d.hVel); }
  }
  // let go: up to speed, a voice takes over; parked, at rest where it was left
  if (d.hand == 2) {
    const double want = d.playing ? effRate(d) : 0.0;
    // (within 2 %: the crossfade to the voice hides the rest)
    if (d.playing && std::fabs(d.hVel - want) < 0.02 * want) handOff(d);
    else if (!d.playing && std::fabs(d.hVel) < 2e-3) {
      d.hand = 0; d.head = d.hHead;
      d.hWeight.set(0, (int)(E->rate * 0.004));
    }
  }
  if (d.hand == 0 && !d.hWeight.moving() && d.hWeight.now <= 0) d.handLive = false;
}

// ------------------------------------------------------------------ commands
void applyPad(const Cmd& c) {
  if (c.kind == kPadsLevel) { E->padsLevel.set(c.f0, (int)(c.d0 * E->rate)); return; }
  if (c.i0 < 0 || c.i0 >= WE_PADS) return;
  Pad& p = E->pads[(size_t)c.i0];
  switch (c.kind) {
    case kPadPlay: {
      Source* s = nullptr;
      { std::lock_guard<std::mutex> g(E->srcLock);
        if (c.i1 > 0 && c.i1 < (int)E->sources.size()) s = E->sources[(size_t)c.i1]; }
      p.src = s;
      p.on = s != nullptr;
      p.waiting = true;
      p.stopping = false;
      p.at = c.d0;
      p.from = (int64_t)std::max(0.0, c.d1 * E->rate);
      p.to = c.d2 > c.d1 ? (int64_t)(c.d2 * E->rate) : 0;
      p.pos = p.from;
      p.loop = c.i2 != 0;
      p.gain.set(c.f0, 0);
      p.fade.set(1, 0);
      break;
    }
    case kPadStop:
      if (c.d0 <= 0) { p.on = false; }
      else { p.fade.set(0, std::max(1, (int)(c.d0 * E->rate))); p.stopping = true; }
      break;
    case kPadGain: p.gain.set(c.f0, (int)(c.d0 * E->rate)); break;
    default: break;
  }
}

// The pads into `out`, the block heard at `at`: each from its moment, under the board's
// level.
void renderPads(float* out, int n, double at) {
  bool any = false;
  for (auto& p : E->pads) any = any || p.on;
  if (!any) {
    for (int i = 0; i < WE_PADS; i++) E->padOn[i].store(0, std::memory_order_relaxed);
    for (int k = 0; k < n; k++) E->padsLevel.next();
    return;
  }
  std::memset(E->padBuf, 0, sizeof(float) * (size_t)n * 2);
  const double span = (double)n / E->rate;
  for (int i = 0; i < WE_PADS; i++) {
    Pad& p = E->pads[(size_t)i];
    if (!p.on || !p.src) {
      p.on = false;
      E->padOn[i].store(0, std::memory_order_relaxed);
      continue;
    }
    int k0 = 0;
    if (p.waiting) {
      if (p.at >= at + span) {
        E->padOn[i].store(1, std::memory_order_relaxed);
        continue;
      }
      k0 = p.at > at ? std::min(n, (int)((p.at - at) * E->rate)) : 0;
      p.waiting = false;
    }
    const int64_t avail = p.src->frames.load(std::memory_order_acquire);
    const bool whole = p.src->done.load(std::memory_order_acquire);
    const int64_t end = p.to > p.from ? std::min(p.to, avail) : avail;
    const bool endKnown = whole || (p.to > p.from && avail >= p.to);
    const int ch = p.src->channels;
    for (int k = k0; k < n; k++) {
      if (p.pos >= end) {
        if (!endKnown) break;                          // still coming in: wait for it
        if (p.loop && end > p.from) p.pos = p.from;
        else { p.on = false; break; }
      }
      const int16_t* f = p.src->frame(p.pos);
      const float l = f[0] / 32768.0f, r = ch > 1 ? f[1] / 32768.0f : l;
      const float g = p.gain.next() * p.fade.next();
      E->padBuf[k * 2] += l * g;
      E->padBuf[k * 2 + 1] += r * g;
      p.pos++;
      if (p.stopping && !p.fade.moving()) { p.on = false; break; }
    }
    E->padOn[i].store(p.on ? 1 : 0, std::memory_order_relaxed);
    E->padPos[i].store((double)p.pos / E->rate, std::memory_order_relaxed);
  }
  for (int k = 0; k < n; k++) {
    const float lv = E->padsLevel.next();
    out[k * 2] += E->padBuf[k * 2] * lv;
    out[k * 2 + 1] += E->padBuf[k * 2 + 1] * lv;
  }
}

// rekordbox's BEAT FX and RELEASE FX: the units' own, not a deck's.
void applyFx(const Cmd& c) {
  switch (c.kind) {
    case kBeatFx: {
      const int u = std::clamp(c.i0, 0, 1);
      E->fxTarget[u] = std::clamp(c.deck, -1, WE_DECKS - 1);
      E->fxTempo[u] = std::clamp(c.i1 >> 8, 0, WE_DECKS - 1);
      E->fxBpm[u] = c.d1;
      E->fx[u].set(c.i1 & 0xFF, c.i2 != 0, c.f0, c.d0, c.f1);
      break;
    }
    case kReleaseFx: {
      const int u = std::clamp(c.i0, 0, 1);
      E->release[u].set(c.i1, c.i2 != 0, c.d0);
      // held, it lets go of the unit's BEAT FX
      if (c.i2) E->fx[u].set(-1, false, E->fx[u].level, 0, E->fx[u].param);
      break;
    }
    default: break;
  }
}

void apply(const Cmd& c) {
  if (c.kind == kBeatFx || c.kind == kReleaseFx) { applyFx(c); return; }
  if (c.kind == kMaster) { E->master.set(c.f0, (int)(E->rate * 0.02)); return; }
  // i0: a band (its dB in f0), or -1: on or off (i1) with the preamp's dB (f0)
  if (c.kind == kMasterEq) {
    if (c.i0 < 0) E->meq.setOn(c.i1 != 0, c.f0, (int)(E->rate * 0.05));
    else E->meq.setBand(c.i0, c.f0);
    return;
  }
  if (c.kind == kCueMix) { E->cueMix.set(c.f0, (int)(E->rate * 0.02)); E->cueLevel.set(c.f1, (int)(E->rate * 0.02)); return; }
  if (c.kind == kPadPlay || c.kind == kPadStop || c.kind == kPadGain || c.kind == kPadsLevel) { applyPad(c); return; }
  if (c.kind == kFreeSource) {
    E->pendingFree.push_back(c.i0);
    return;
  }
  if (c.deck < 0 || c.deck >= WE_DECKS) return;
  Deck& d = E->decks[c.deck];
  const int ramp = (int)(c.d0 * E->rate);
  switch (c.kind) {
    case kSource: {
      Source* s = nullptr;
      { std::lock_guard<std::mutex> g(E->srcLock);
        if (c.i1 > 0 && c.i1 < (int)E->sources.size()) s = E->sources[(size_t)c.i1]; }
      d.slots[(size_t)c.i0].src = s;
      break;
    }
    case kSourceGain: {
      auto& s = d.slots[(size_t)c.i0];
      // A slot that was silent comes up from nothing, not from where it last was.
      s.gain.set(c.f0, ramp); s.pair[0].set(c.f1, ramp); s.pair[1].set(c.f2, ramp); s.pair[2].set(c.f3, ramp);
      break;
    }
    case kPlay:
      if (d.starved) { if (!c.i0) d.starved = false; }   // (still to play: once it is in)
      else play(d, c.i0 != 0);
      if (!c.i0) d.braking = false;
      break;
    case kSeek: jump(d, secToFrame(c.d0)); break;
    case kRate: if (d.master < 0) d.rate = std::clamp(c.d0, kRateMin, kRateMax); break;
    case kBend: d.bend = std::clamp(c.d0, kRateMin, kRateMax); break;
    case kKeylock:
      if ((c.i0 != 0) != d.keylock) {
        d.keylock = c.i0 != 0;
        if (d.playing) jump(d, heardOf(d), (int)(E->rate * 0.01));
      }
      break;
    case kShift: d.pitch = std::pow(2.0, c.d0 / 12.0); break;
    case kBeats: {
      std::lock_guard<std::mutex> g(E->retireLock);
      if (d.beats) E->retiredBeats.push_back(d.beats);
      d.beats = c.beats;
      break;
    }
    case kSync:
      if (c.i0 < 0 || c.i0 >= WE_DECKS || c.i0 == c.deck) { d.master = -1; d.trim = 1; d.snapPending = false; break; }
      // The master never follows its follower, however far round: SYNC passes to it.
      // Left following, each would set its tempo from the other's every block, and
      // with their folds a factor of two apart both rates halve every block, to
      // nothing in a tenth of a second (the stretcher crashed at the bottom).
      for (int k = c.i0, hops = 0; k >= 0 && hops < WE_DECKS; k = E->decks[(size_t)k].master, hops++) {
        Deck& x = E->decks[(size_t)k];
        if (x.master == c.deck) { x.master = -1; x.trim = 1; x.snapPending = false; break; }
      }
      d.master = c.i0; d.every = std::max(1, c.i1); d.offset = c.d0;
      d.heardNow = heardOf(d);
      { double e, r; if (syncError(d, E->decks[(size_t)c.i0], e, r, true)) d.rate = std::clamp(r, kRateMin, kRateMax); }
      d.snapPending = true;
      break;
    case kBarOne: d.barOne = c.i0; break;
    case kStart: {
      if (c.i0 < 0 || c.i0 >= WE_DECKS) { play(d, true); break; }
      Deck& m = E->decks[(size_t)c.i0];
      d.every = std::max(1, c.i1); d.offset = c.d0;
      m.heardNow = heardOf(m);
      if (c.d1 >= 0 && m.playing) {
        d.startMaster = c.i0; d.startAt = secToFrame(c.d1); d.startWaiting = true;
      } else {
        if (hasGrid(d) && hasGrid(m)) d.head = inStepNear(d, m, d.head);
        play(d, true);
      }
      if (d.master == c.i0) d.snapPending = false;
      break;
    }
    case kSyncOffset: d.offset = c.d0; break;
    case kSyncOctave:
      // Half or double the beat the follower locks to: the tempo at once, and put
      // in step with one jump (as SYNC pressed with both playing is).
      d.octave = std::clamp(c.d0, 0.125, 8.0);
      if (d.master >= 0 && d.master < WE_DECKS) {
        Deck& m = E->decks[(size_t)d.master];
        d.heardNow = heardOf(d); m.heardNow = heardOf(m);
        double e, r; if (syncError(d, m, e, r, true)) d.rate = std::clamp(r, kRateMin, kRateMax);
        d.snapPending = true;
      }
      break;
    case kAlign:
      if (c.i0 < 0 || c.i0 >= WE_DECKS || c.i0 == c.deck) break;
      if (d.master < 0) { d.every = std::max(1, c.i1); d.offset = c.d0; }
      d.alignOnce = true;
      { Deck& m = E->decks[(size_t)c.i0]; d.heardNow = heardOf(d); m.heardNow = heardOf(m);
        double e, r; if (d.playing && m.playing && syncError(d, m, e, r, true) && std::fabs(e) > 0.0002) jump(d, d.heardNow + secToFrame(e)); }
      break;
    case kLoop: {
      if (c.d1 <= c.d0) { d.looping = false; break; }
      d.loopA = secToFrame(c.d0); d.loopB = secToFrame(c.d1); d.looping = true;
      const double len = d.loopB - d.loopA;
      if (d.playing) {
        Voice& v = activeVoice(d);
        if (v.used && v.head >= d.loopB) {
          // Read past the end already (the stretcher reads ahead): again from where
          // the ear is, folded into the loop if the ear is past its end too.
          double h = heardOf(d);
          if (h >= d.loopB) h = d.loopA + std::fmod(h - d.loopA, len);
          jump(d, h);
        }
      } else if (d.head >= d.loopB) {
        d.head = d.loopA + std::fmod(d.head - d.loopA, len);
      }
      break;
    }
    case kLoopBeats: {
      if (!hasGrid(d)) break;
      const double at = frameToSec(heardOf(d));
      double from = std::floor(beatIndexAt(d, at) + 1e-6);
      if (c.i0) {
        // the bar's first beat if it was passed within a beat, else the next
        const double rel = from - d.barOne;
        const double bar = std::floor(rel / 4) * 4 + d.barOne;
        from = (from - bar < 1) ? bar : bar + 4;
      }
      const double a = beatTime(d, from), b = beatTime(d, from + c.d1);
      Cmd l{kLoop}; l.deck = c.deck; l.d0 = a; l.d1 = b;
      apply(l);
      break;
    }
    case kLevel: d.level.set(c.f0, ramp); break;
    case kCue: d.cue.set(c.f0, ramp); break;
    case kEq: d.bands.set(c.f0, c.f1, c.f2, ramp); break;
    case kFilter: d.filter.set(c.f0); break;
    case kGate: d.gateDepth = c.f0; d.gatePeriod = c.d1; d.gateOrigin = c.d2; break;
    case kEcho: d.echo.set(c.f0, c.f1, c.d1, (int)(E->rate * 0.03)); break;
    case kColorFx: d.color.setKind(c.i0, c.f1); d.color.knob = std::clamp(c.f0, -1.f, 1.f); break;
    case kSlip:
      d.slip = c.i0 != 0;
      if (!d.slip) d.slipping = 0;
      break;
    case kSlipLoop:
      if (c.i0) {
        if (d.slip && d.playing && !(d.slipping & 2)) {
          if (!d.slipping) d.slipHead = heardOf(d);
          d.slipping |= 2;
        }
      } else {
        slipRelease(d, 2);
      }
      break;
    case kScratch: handOn(d, c.i0 != 0); break;
    case kScratchBy:
      if (d.hand == 1) d.hTarget = std::clamp(d.hTarget + secToFrame(c.d0), 0.0, std::max(0.0, deckLength(d)));
      break;
    case kBrake:
      if (!d.playing || d.hand) break;
      d.braking = true; d.brakeTotal = d.brakeLeft = std::max(0.05, c.d0);
      jump(d, heardOf(d), (int)(E->rate * 0.005));  // onto a resampler: the pitch must fall
      break;
    default: break;
  }
}

// ------------------------------------------------------------------ the effects
// A deck's beat as heard now (seconds) and the beats counted from its bar's one.
void deckBeat(const Deck& d, double& beatSec, double& beatPos) {
  if (!hasGrid(d)) { beatSec = 0.5; beatPos = 0; return; }
  const double sec = frameToSec(d.heardNow);
  beatSec = periodAt(d, sec) / std::max(0.05, effRate(d));
  beatPos = beatIndexAt(d, sec) - d.barOne;
}

// A unit's beat: its deck's, or the tapped tempo's.
void unitBeat(int u, double& beatSec, double& beatPos) {
  const Deck& t = E->decks[(size_t)E->fxTempo[u]];
  if (E->fxBpm[u] > 1 || !hasGrid(t)) {
    beatSec = E->fxBpm[u] > 1 ? 60.0 / E->fxBpm[u] : 0.5;
    beatPos = E->fxPos[u];
    return;
  }
  deckBeat(t, beatSec, beatPos);
}

bool unitOn(int u, int target) {
  return E->fxTarget[u] == target && (E->fx[u].active() || E->release[u].active());
}

// The units on `target` (a deck, or -1 the master) over this block of it.
void runUnits(int target, float* lr, int n) {
  for (int u = 0; u < 2; u++) {
    if (E->fxTarget[u] != target) continue;
    double bs, bp;
    unitBeat(u, bs, bp);
    if (E->release[u].active() || E->release[u].kind == kRfxEcho) E->release[u].run(lr, n, bs);
    if (E->fx[u].active()) E->fx[u].run(lr, n, bs, bp);
    E->fxPos[u] += (double)n / (std::max(0.05, bs) * E->rate);
  }
}

// ------------------------------------------------------------------ a record still coming in
constexpr double kStarveAt = 0.12;   // seconds decoded ahead of the reading head: fewer, it waits
constexpr double kFedAt = 0.4;       // and goes on once this many are in (or all of it)

// Whether the deck, reading at `head`, has less than `ahead` seconds of its record in and
// more to come. A loop whose end is in never runs dry.
bool runsDry(const Deck& d, double head, double ahead) {
  int64_t in = 0; bool any = false, whole = true;
  for (auto& sl : d.slots) {
    if (!sl.src || sl.gain.target <= 0) continue;
    any = true;
    whole = whole && sl.src->done.load(std::memory_order_acquire);
    in = std::max(in, sl.src->frames.load(std::memory_order_acquire));
  }
  if (!any || whole) return false;
  if (d.looping && head < d.loopB && (double)in >= d.loopB) return false;
  return head + ahead * E->rate > (double)in;
}

// Holds a playing deck that has caught up with its record's decoding, and lets it go.
// (A hand on the record reads what there is.)
void waitForRecord(Deck& d) {
  if (d.hand || d.handLive || d.braking) return;
  if (d.starved) {
    if (!runsDry(d, d.head, kFedAt)) { d.starved = false; play(d, true); }
  } else if (d.playing) {
    // (the stretcher reads ahead of what is heard: its reading head is what runs dry)
    if (runsDry(d, activeVoice(d).head, kStarveAt)) { play(d, false); d.starved = true; }
  }
}

// ------------------------------------------------------------------ a block
void renderDeck(Deck& d, int n) {
  std::memset(d.buf, 0, sizeof(float) * (size_t)n * 2);
  // SLIP: kept with the record while nothing holds it, running on at its tempo while held
  if (d.slip) {
    if (!d.slipping) d.slipHead = d.heardNow;
    else if (d.playing) d.slipHead += (double)n * d.rate * d.trim;
  }
  d.cueHeard = false;
  int from = 0;
  if (d.startWaiting && d.startMaster >= 0) {
    Deck& m = E->decks[(size_t)d.startMaster];
    if (!m.playing) {
      d.startWaiting = false; play(d, true);
    } else {
      // the master heard at startAt within this block?
      const double dt = (d.startAt - m.heardNow) / effRate(m);  // output frames until then
      const int k = (int)std::floor(dt + 0.5);
      if (k < n) {
        d.startWaiting = false;
        // On its beat to the sample, whatever it was parked a hair off: the beat of
        // its own nearest where it waits, lined up with the master's at that moment.
        if (hasGrid(d) && hasGrid(m)) d.head = inStepAt(d, m, frameToSec(d.startAt), d.head);
        play(d, true);
        from = std::max(0, k);
      }
    }
  }
  if (d.braking) {
    d.brakeLeft -= (double)n / E->rate;
    const double k = std::max(0.0, d.brakeLeft / d.brakeTotal);
    d.bend = 0.02 + 0.98 * k * k;
    if (d.brakeLeft <= 0) { play(d, false); d.braking = false; d.bend = 1; }
  }
  waitForRecord(d);
  E->pace[(size_t)d.index].store(effRate(d), std::memory_order_relaxed);
  E->starved[(size_t)d.index].store(d.starved, std::memory_order_release);
  // (a deck stopped still sounds while an effect on it rings out)
  const bool fxHere = unitOn(0, d.index) || unitOn(1, d.index) || d.color.busy();
  if (!d.playing && !d.handLive && !d.voices[0].used && !d.voices[1].used && !fxHere) return;
  const double r = effRate(d);
  for (auto& v : d.voices) {
    if (!v.used) continue;
    if (!v.dying) voiceRatio(v, r);
    voiceRender(d, v, d.buf, &v == &activeVoice(d) ? from : 0, n);
    if (v.dying && !v.weight.moving() && v.weight.now <= 0) v.used = false;
  }
  if (d.handLive) renderHand(d, n);
  if (d.playing && !d.hand && !activeVoice(d).used) d.playing = false;
  // Off the end of the record (all of it decoded): stopped there.
  if (d.playing && !d.looping && !d.hand) {
    int64_t len = 0; bool done = true;
    for (auto& sl : d.slots) if (sl.src && sl.gain.target > 0) { len = std::max(len, sl.src->frames.load()); done = done && sl.src->done.load(); }
    if (done && len > 0 && d.heardNow >= (double)len) {
      play(d, false); d.head = (double)len; d.ended++;
    }
  }
  // gate, off the record's own clock
  if (d.gateDepth > 0.001f && d.gatePeriod > 0.001) {
    const double t0 = frameToSec(d.heardNow), dt = r / E->rate;
    for (int k = 0; k < n; k++) {
      const double t = t0 + dt * k;
      const float g = 1.f - d.gateDepth * (float)(0.5 - 0.5 * std::cos(2 * kPi * (t - d.gateOrigin) / d.gatePeriod));
      d.buf[k * 2] *= g; d.buf[k * 2 + 1] *= g;
    }
  }
  d.echo.run(d.buf, n);
  d.bands.run(d.buf, n);
  d.filter.run(d.buf, n);
  {
    double bs, bp;
    deckBeat(d, bs, bp);
    d.color.run(d.buf, n, bs);
  }
  // the headphones' copy: everything the deck does to its sound, but not its fader
  if (E->cueWanted && (d.cue.target > 0 || d.cue.now > 0 || d.cue.moving())) {
    for (int k = 0; k < n; k++) {
      const float g = d.cue.next() * 0.5956621f;
      d.cueBuf[k * 2] = d.buf[k * 2] * g; d.cueBuf[k * 2 + 1] = d.buf[k * 2 + 1] * g;
    }
    d.cueHeard = true;
  }
  for (int k = 0; k < n; k++) {
    const float g = d.level.next() * 0.5956621f;  // -4.5 dB headroom, as the old chain
    d.buf[k * 2] *= g; d.buf[k * 2 + 1] *= g;
  }
  // the BEAT FX on this deck, after its fader (as a DJM's: its echoes ring on as the fader
  // comes down)
  runUnits(d.index, d.buf, n);
  float pl = 0, pr = 0;
  for (int k = 0; k < n; k++) { pl = std::max(pl, std::fabs(d.buf[k * 2])); pr = std::max(pr, std::fabs(d.buf[k * 2 + 1])); }
  d.peakL = std::max(d.peakL, pl); d.peakR = std::max(d.peakR, pr);
}

void publish(Deck& d, double at) {
  State& st = E->states[(size_t)d.index];
  st.seq.fetch_add(1, std::memory_order_acq_rel);
  auto& s = st.s;
  s.heard = frameToSec(d.heardNow);
  s.at = at;
  // under the hand: the record's own speed, backwards negative
  s.rate = d.handLive ? d.hVel : d.playing ? effRate(d) : 0;
  int64_t len = 0;
  for (auto& sl : d.slots) if (sl.src) len = std::max(len, sl.src->frames.load());
  s.length = frameToSec((double)len);
  s.loop_a = frameToSec(d.loopA); s.loop_b = frameToSec(d.loopB);
  s.phase_error = d.phaseError;
  s.moves = d.moves;
  s.playing = d.playing || d.startWaiting || d.starved; s.looping = d.looping; s.synced = d.master >= 0; s.braking = d.braking;
  s.ended = d.ended;
  s.peak_l = std::max(s.peak_l, d.peakL); s.peak_r = std::max(s.peak_r, d.peakR);
  d.peakL = d.peakR = 0;
  st.seq.fetch_add(1, std::memory_order_acq_rel);
}

// The block, as mono, into the tap: each deck's (post fader) and the master's.
void tapWrite(const float* out, int n, double at) {
  Tap& t = E->tap;
  const bool on = now() - t.asked.load(std::memory_order_relaxed) < 10.0;
  if (!on) { t.wasOn = false; return; }
  if (!t.wasOn) { t.wasOn = true; t.restart.fetch_add(1, std::memory_order_release); }
  const int64_t w = t.written.load(std::memory_order_relaxed);
  for (int b = 0; b < kBuses; b++) {
    const float* src = b < WE_DECKS ? E->decks[(size_t)b].buf : out;
    float* dst = t.ring[(size_t)b].data();
    for (int k = 0; k < n; k++) dst[(size_t)((w + k) & (kTap - 1))] = 0.5f * (src[k * 2] + src[k * 2 + 1]);
  }
  const int64_t bc = t.blockCount.load(std::memory_order_relaxed);
  BlockTime& bt = t.blocks[(size_t)(bc % kBlockTimes)];
  bt.frame.store(w, std::memory_order_relaxed);
  bt.at.store(at, std::memory_order_relaxed);
  t.blockCount.store(bc + 1, std::memory_order_release);
  t.written.store(w + n, std::memory_order_release);
}

void block(float* out, int n, float** deckOut, double at, float* cue) {
  // commands, if Dart is not adding to them this very moment
  if (E->cmdLock.try_lock()) {
    E->taking.swap(E->cmds);
    E->cmdLock.unlock();
    for (auto& c : E->taking) apply(c);
    E->taking.clear();
  }
  // sources Dart freed, once no deck plays them
  if (!E->pendingFree.empty() && E->retireLock.try_lock()) {
    for (size_t i = 0; i < E->pendingFree.size();) {
      const int id = E->pendingFree[i];
      Source* s = nullptr;
      { std::lock_guard<std::mutex> g(E->srcLock); if (id > 0 && id < (int)E->sources.size()) s = E->sources[(size_t)id]; }
      bool inUse = false;
      for (auto& d : E->decks) for (auto& sl : d.slots) if (sl.src == s) inUse = true;
      for (auto& p : E->pads) if (p.on && p.src == s) inUse = true;
      if (!inUse && s) { E->retiredSources.push_back(s); E->pendingFree.erase(E->pendingFree.begin() + (long)i); }
      else if (!s) E->pendingFree.erase(E->pendingFree.begin() + (long)i);
      else i++;
    }
    E->retireLock.unlock();
  }
  for (auto& d : E->decks) d.heardNow = heardOf(d);
  for (auto& d : E->decks) syncBlock(d);
  std::memset(out, 0, sizeof(float) * (size_t)n * 2);
  for (auto& d : E->decks) {
    renderDeck(d, n);
    if (deckOut && deckOut[d.index]) std::memcpy(deckOut[d.index], d.buf, sizeof(float) * (size_t)n * 2);
    for (int k = 0; k < n * 2; k++) out[k] += d.buf[k];
  }
  renderPads(out, n, at);
  if (E->split) {
    Deck& a = E->decks[0]; Deck& b = E->decks[1];
    for (int k = 0; k < n; k++) {
      out[k * 2] = 0.5f * (a.buf[k * 2] + a.buf[k * 2 + 1]);
      out[k * 2 + 1] = 0.5f * (b.buf[k * 2] + b.buf[k * 2 + 1]);
    }
  } else {
    for (int k = 0; k < n; k++) { const float g = E->master.next(); out[k * 2] *= g; out[k * 2 + 1] *= g; }
    runUnits(-1, out, n);
  }
  // the headphones: the cued decks (before their faders) and the master (after its
  // level, before its limiter), blended
  if (cue) std::memset(cue, 0, sizeof(float) * (size_t)n * 2);
  if (cue && E->cueWanted) {
    for (auto& d : E->decks) {
      if (!d.cueHeard) continue;
      for (int k = 0; k < n * 2; k++) cue[k] += d.cueBuf[k];
    }
    for (int k = 0; k < n; k++) {
      const float m = E->cueMix.next(), lv = E->cueLevel.next();
      cue[k * 2] = (cue[k * 2] * (1 - m) + out[k * 2] * m) * lv;
      cue[k * 2 + 1] = (cue[k * 2 + 1] * (1 - m) + out[k * 2 + 1] * m) * lv;
    }
    E->cueLimiter.run(cue, n);
  }
  if (!E->split) { E->meq.run(out, n); E->limiter.run(out, n); }
  // REC: the block into the ring (a full ring drops it, counted)
  if (E->recOn.load(std::memory_order_relaxed) && !E->recRing.empty()) {
    const int64_t cap = (int64_t)E->recRing.size() / 2;
    const int64_t w = E->recWritten.load(std::memory_order_relaxed), r = E->recRead.load(std::memory_order_acquire);
    if (w - r + n <= cap) {
      for (int k = 0; k < n; k++) {
        const size_t at = (size_t)((w + k) % cap) * 2;
        E->recRing[at] = out[k * 2]; E->recRing[at + 1] = out[k * 2 + 1];
      }
      E->recWritten.store(w + n, std::memory_order_release);
    } else {
      E->recDropped.fetch_add(n, std::memory_order_relaxed);
    }
  }
  for (auto& d : E->decks) publish(d, at);
  tapWrite(out, n, at);
}

// t0: when the sound card asked for these frames. Each block is heard `latency`
// after that, plus the frames before it in the same call — not after the moment it
// happens to be rendered, which on a busy machine is later and later through the call.
void renderAll(float* out, int frames, float** deckOut, double t0 = 0, float* cue = nullptr) {
  int done = 0;
  float* dk[WE_DECKS];
  while (done < frames) {
    const int n = std::min(kBlock, frames - done);
    const double at = E->device ? t0 + E->latency + (double)done / E->rate : (double)E->rendered.load() / E->rate;
    for (int i = 0; i < WE_DECKS; i++) dk[i] = deckOut && deckOut[i] ? deckOut[i] + (size_t)done * 2 : nullptr;
    block(out + (size_t)done * 2, n, deckOut ? dk : nullptr, at, cue ? cue + (size_t)done * 2 : nullptr);
    done += n;
    E->rendered.fetch_add(n);
  }
}

// Every keylocked deck onto the stretcher the run is on now, where it is heard: a
// jump to its own place, crossfaded over 30 ms.
void revoiceAll() {
  for (auto& d : E->decks) {
    if (!d.playing || !d.keylock || d.braking) continue;
    Voice& v = activeVoice(d);
    if (!v.used || !v.keylock || v.faster == E->faster.load()) continue;
    jump(d, heardOf(d), (int)(E->rate * 0.03));
  }
}

bool anyKeylocked() {
  for (auto& d : E->decks) if (d.playing && d.keylock && !d.braking) return true;
  return false;
}

// How much later than its block a bus is heard: a deck's sound still goes through
// the master's limiter, which holds it back by its look-ahead.
double busDelay(int bus) {
  return bus < WE_DECKS && !E->split ? (double)E->limiter.delayFrames() / E->rate : 0.0;
}

// When tap frame f is heard: from the block it was written in.
double tapTimeOf(Tap& t, int64_t f) {
  const int64_t count = t.blockCount.load(std::memory_order_acquire);
  if (count == 0) return 0;
  if (t.blockAt < count - kBlockTimes + 1) t.blockAt = count - kBlockTimes + 1;
  if (t.blockAt < 0) t.blockAt = 0;
  if (t.blockAt >= count) t.blockAt = count - 1;
  const int64_t oldest = std::max<int64_t>(0, count - kBlockTimes + 1);
  while (t.blockAt > oldest && t.blocks[(size_t)(t.blockAt % kBlockTimes)].frame.load(std::memory_order_relaxed) > f) t.blockAt--;
  while (t.blockAt + 1 < count && t.blocks[(size_t)((t.blockAt + 1) % kBlockTimes)].frame.load(std::memory_order_relaxed) <= f) t.blockAt++;
  const BlockTime& b = t.blocks[(size_t)(t.blockAt % kBlockTimes)];
  return b.at.load(std::memory_order_relaxed) + (double)(f - b.frame.load(std::memory_order_relaxed)) / E->rate;
}

// Measures what the tap holds that has not been: the measuring thread's, or the
// offline render's own after each render.
void tapMeasure() {
  Tap& t = E->tap;
  const int64_t restart = t.restart.load(std::memory_order_acquire);
  const int64_t w = t.written.load(std::memory_order_acquire);
  if (restart != t.restartSeen) {
    // Off and on again: the measures start afresh from what is new.
    t.restartSeen = restart;
    for (int b = 0; b < kBuses; b++) t.analyzers[(size_t)b].init(E->rate, b == WE_DECKS);
    t.read = t.origin = w;
  }
  // Fallen behind by more than the ring holds: start afresh from what is still there.
  if (w - t.read > kTap - 4096) {
    t.read = t.origin = w - kTap / 2;
    for (int b = 0; b < kBuses; b++) t.analyzers[(size_t)b].init(E->rate, b == WE_DECKS);
  }
  while (t.read < w) {
    const int n = (int)std::min<int64_t>(kBlock, w - t.read);
    for (int b = 0; b < kBuses; b++) {
      float* m = E->tapMono[b];
      const float* ring = t.ring[(size_t)b].data();
      for (int k = 0; k < n; k++) m[k] = ring[(size_t)((t.read + k) & (kTap - 1))];
      // The analyzer counts frames from its own start, which was tap frame `origin`.
      t.analyzers[(size_t)b].feed(m, n, [&](const FeatureRow& row0, int64_t hopEnd) {
        FeatureRow row = row0;
        row.at = tapTimeOf(t, t.origin + hopEnd - 1) + busDelay(b);
        auto& count = t.rowCount[(size_t)b];
        const int64_t c = count.load(std::memory_order_relaxed);
        RowSlot& slot = t.rows[(size_t)b][(size_t)(c % kRows)];
        slot.seq.fetch_add(1, std::memory_order_acq_rel);
        slot.r = row;
        slot.seq.fetch_add(1, std::memory_order_acq_rel);
        count.store(c + 1, std::memory_order_release);
      });
    }
    t.read += n;
  }
}

// The master (and the headphones, where they go) into the device's own channels.
void renderOut(float* out, int frames, double t0) {
  const bool cueHere = E->cueCh >= 0 || E->splitCue;
  if (E->outCh == 2 && !cueHere && !E->hasCueDev && E->masterCh == 0) {
    renderAll(out, frames, nullptr, t0);
    return;
  }
  const int ch = E->outCh;
  const int cap = (int)(E->mixBuf.size() / 2);
  const bool wantCue = cueHere || E->hasCueDev;
  int done = 0;
  while (done < frames) {
    const int n = std::min(cap, frames - done);
    float* m = E->mixBuf.data();
    float* c = E->cueAll.data();
    renderAll(m, n, nullptr, t0 + (double)done / E->rate, wantCue ? c : nullptr);
    float* o = out + (size_t)done * (size_t)ch;
    std::memset(o, 0, sizeof(float) * (size_t)n * (size_t)ch);
    if (E->splitCue) {
      // one stereo pair: the headphones in the left ear, the master in the right, each mono
      for (int k = 0; k < n; k++) {
        o[k * ch + E->masterCh] = 0.5f * (c[k * 2] + c[k * 2 + 1]);
        o[k * ch + E->masterCh + 1] = 0.5f * (m[k * 2] + m[k * 2 + 1]);
      }
    } else {
      for (int k = 0; k < n; k++) { o[k * ch + E->masterCh] = m[k * 2]; o[k * ch + E->masterCh + 1] = m[k * 2 + 1]; }
      if (E->cueCh >= 0)
        for (int k = 0; k < n; k++) { o[k * ch + E->cueCh] = c[k * 2]; o[k * ch + E->cueCh + 1] = c[k * 2 + 1]; }
    }
    if (E->hasCueDev) E->ring.write(c, n);
    done += n;
  }
}

void cueCallback(ma_device*, void* out, const void*, ma_uint32 frames) {
  if (!E) return;
  float* o = (float*)out;
  std::memset(o, 0, sizeof(float) * (size_t)frames * (size_t)E->cueDevCh);
  E->ring.read(o, (int)frames, E->cueDevCh, E->cueDevAt);
}

// A device stopped that no one stopped: unplugged, most likely.
void notified(const ma_device_notification* n) {
  if (!E || n->type != ma_device_notification_type_stopped || E->rerouting.load()) return;
  if (n->pDevice == &E->cueDev) E->cueLost.store(1); else E->lost.store(1);
}

void callback(ma_device*, void* out, const void*, ma_uint32 frames) {
  if (!E) return;
  const double t0 = now();
  if (E->revoice) { E->revoice = false; revoiceAll(); }
  renderOut((float*)out, (int)frames, t0);
  // How long that took against the time there was.
  const double budget = (double)frames / E->rate;
  const float load = (float)((now() - t0) / budget);
  const float a = (float)std::min(1.0, budget / 1.0);
  E->loadAvg.store(E->loadAvg.load() + (load - E->loadAvg.load()) * a);
  if (load > E->loadWorst.load()) E->loadWorst.store(load);
  E->lateScore *= std::exp(-budget / 5.0);
  if (load > 1.0f) { E->late.fetch_add(1); E->lateScore += 1; }
  // Too much for this machine with keylocked decks on R3: R2 from here on. Three late
  // calls within seconds, or most of the time there is spent.
  if (!E->faster.load() && !E->stretchPinned && anyKeylocked() && (E->lateScore >= 3 || E->loadAvg.load() > 0.6f)) {
    E->faster.store(true);
    E->revoice = true;
  }
}

void push(const Cmd& c) {
  if (!E) return;
  std::lock_guard<std::mutex> g(E->cmdLock);
  E->cmds.push_back(c);
}

void freeRetired() {
  if (!E) return;
  std::vector<std::vector<double>*> b;
  std::vector<Source*> s;
  { std::lock_guard<std::mutex> g(E->retireLock); b.swap(E->retiredBeats); s.swap(E->retiredSources); }
  for (auto* x : b) delete x;
  for (auto* x : s) {
    std::lock_guard<std::mutex> g(E->srcLock);
    for (auto& p : E->sources) if (p == x) p = nullptr;
    delete x;
  }
}

// The main device's config: `channels` (0: the device's own), at `rate` (0: its own).
ma_device_config mainConfig(ma_uint32 channels, ma_uint32 rate) {
  ma_device_config cfg = ma_device_config_init(ma_device_type_playback);
  cfg.playback.format = ma_format_f32;
  cfg.playback.channels = channels;
  cfg.sampleRate = rate;
  cfg.dataCallback = callback;
  cfg.notificationCallback = notified;
  cfg.noClip = MA_TRUE;
  if (E && E->period > 0) {
    cfg.periodSizeInFrames = (ma_uint32)E->period;
    cfg.performanceProfile = E->period <= 256 ? ma_performance_profile_low_latency : ma_performance_profile_conservative;
  }
  return cfg;
}

// ------------------------------------------------------------------ the outputs
struct Found {
  ma_device_id id{};
  std::string name;
  int channels = 0;       // the most it takes (0: not known)
  bool isDefault = false;
};

// Every output the system has, with what each takes.
std::vector<Found> outputs(ma_context* ctx) {
  std::vector<Found> all;
  ma_device_info* infos = nullptr;
  ma_uint32 count = 0;
  if (ma_context_get_devices(ctx, &infos, &count, nullptr, nullptr) != MA_SUCCESS) return all;
  for (ma_uint32 i = 0; i < count; i++) {
    Found f;
    f.id = infos[i].id;
    f.name = infos[i].name;
    f.isDefault = infos[i].isDefault != 0;
    ma_device_info full{};
    if (ma_context_get_device_info(ctx, ma_device_type_playback, &infos[i].id, &full) == MA_SUCCESS) {
      for (ma_uint32 k = 0; k < full.nativeDataFormatCount; k++) f.channels = std::max(f.channels, (int)full.nativeDataFormats[k].channels);
    }
    all.push_back(f);
  }
  return all;
}

const Found* findOutput(const std::vector<Found>& all, const char* name) {
  for (auto& f : all) if (f.name == name) return &f;
  return nullptr;
}

void sizeBuffers() {
  const size_t frames = 4096;
  E->mixBuf.assign(frames * 2, 0.f);
  E->cueAll.assign(frames * 2, 0.f);
}

}  // namespace we

using namespace we;

// ------------------------------------------------------------------ the C surface
extern "C" {

WE_API int we_start(int rate, int device) {
  if (E) return 0;
  E = new Engine();
  E->device = device != 0;
  E->rate = rate > 0 ? rate : 48000;
  if (E->device) {
    ma_device_config cfg = mainConfig(2, (ma_uint32)(rate > 0 ? rate : 0));
    // The period: 256 frames where the system's sound server takes them in its stride
    // (PipeWire, measured); on Windows a larger one, so that the stretchers' work —
    // which comes in bursts of a whole FFT frame — has room in each call (WASAPI's own
    // period is 10 ms anyway). Not 1024: shared WASAPI keeps three periods, so 1024 was
    // 64 ms from a hand on a controller to the ears, 512 is 32 ms (256 only 30) — and a
    // machine too slow for it falls back to the R2 stretcher by itself (see callback).
    // WETOWL_ENGINE_PERIOD overrides (1024: the old room).
#ifdef _WIN32
    int period = 512;
#else
    int period = 256;
#endif
    if (const char* pe = std::getenv("WETOWL_ENGINE_PERIOD")) { const int p = std::atoi(pe); if (p >= 64 && p <= 8192) period = p; }
    E->period = period;
    cfg.periodSizeInFrames = (ma_uint32)period;
    cfg.performanceProfile = period <= 256 ? ma_performance_profile_low_latency : ma_performance_profile_conservative;
    {
      const char* rt = std::getenv("WETOWL_ENGINE_RT");
      const bool wantRt = !(rt && rt[0] == '0');
      ma_context_config cc = ma_context_config_init();
      cc.threadPriority = wantRt ? ma_thread_priority_realtime : ma_thread_priority_highest;
      E->hasCtx = ma_context_init(nullptr, 0, &cc, &E->ctx) == MA_SUCCESS;
    }
    if (ma_device_init(E->hasCtx ? &E->ctx : nullptr, &cfg, &E->dev) != MA_SUCCESS) {
      lastError = "no sound card would open";
      if (E->hasCtx) ma_context_uninit(&E->ctx);
      delete E; E = nullptr;
      return 1;
    }
    E->devOpen = true;
    E->rate = (int)E->dev.sampleRate;
    E->latency = (double)(E->dev.playback.internalPeriodSizeInFrames * E->dev.playback.internalPeriods) / E->rate;
  }
  E->shift = E->rate > 50000 ? 4096 : 2048;
  if (const char* st = std::getenv("WETOWL_ENGINE_STRETCH")) {
    if (std::strcmp(st, "faster") == 0) { E->faster.store(true); E->stretchPinned = true; }
    if (std::strcmp(st, "finer") == 0) E->stretchPinned = true;
  }
  { const char* sp = std::getenv("WETOWL_ENGINE_SPLIT"); E->split = sp && sp[0] == '1'; }
  { const char* raw = std::getenv("WETOWL_TAP_RAW"); Analyzer::raw = raw && raw[0] == '1'; }
  E->scratchL.assign(8192, 0.f); E->scratchR.assign(8192, 0.f);
  for (auto& r : E->tap.ring) r.assign((size_t)kTap, 0.f);
  E->limiter.init(E->rate);
  E->meq.init(E->rate);
  E->cueLimiter.init(E->rate);
  E->master.now = E->master.target = 1;
  E->cueMix.now = E->cueMix.target = 0;
  E->cueLevel.now = E->cueLevel.target = 1;
  sizeBuffers();
  for (int i = 0; i < WE_DECKS; i++) {
    Deck& d = E->decks[(size_t)i];
    d.index = i;
    d.level.now = d.level.target = 1;
    d.cue.now = d.cue.target = 0;
    for (auto& s : d.slots) { s.gain.now = s.gain.target = 0; for (auto& p : s.pair) p.now = p.target = 1; }
    d.bands.init(E->rate); d.filter.init(E->rate); d.echo.init(E->rate); d.color.init(E->rate);
  }
  for (int u = 0; u < 2; u++) { E->fx[u].init(E->rate); E->release[u].init(E->rate); }
  E->recRing.assign((size_t)E->rate * 20 * 2, 0.f);  // twenty seconds a writer has to keep up
  if (E->device && ma_device_start(&E->dev) != MA_SUCCESS) {
    E->devOpen = false;
    lastError = "the sound card would not start";
    ma_device_uninit(&E->dev);
    if (E->hasCtx) { ma_context_uninit(&E->ctx); E->hasCtx = false; }
    delete E; E = nullptr;
    return 2;
  }
  if (E->device) {
    // The measuring, every couple of milliseconds: nothing to do while the tap is off.
    E->tap.running = true;
    E->tap.thread = std::thread([] {
      while (E->tap.running.load()) {
        tapMeasure();
        std::this_thread::sleep_for(std::chrono::milliseconds(2));
      }
    });
  }
  return 0;
}

WE_API void we_stop(void) {
  if (!E) return;
  E->rerouting = true;
  if (E->device && E->devOpen) ma_device_uninit(&E->dev);
  if (E->hasCueDev) { ma_device_uninit(&E->cueDev); E->hasCueDev = false; }
  if (E->hasCtx) { ma_context_uninit(&E->ctx); E->hasCtx = false; }
  E->tap.running = false;
  if (E->tap.thread.joinable()) E->tap.thread.join();
  freeRetired();
  for (auto* s : E->sources) delete s;
  for (auto& d : E->decks) delete d.beats;
  delete E; E = nullptr;
}

WE_API const char* we_error(void) { return lastError.c_str(); }
WE_API int we_rate(void) { return E ? E->rate : 0; }
WE_API double we_latency(void) { return E ? E->latency : 0; }
WE_API double we_now(void) { return now(); }

WE_API void we_stretch(int faster) {
  if (!E) return;
  E->stretchPinned = true;
  if (E->faster.exchange(faster != 0) != (faster != 0)) E->revoice = true;
}

WE_API void we_load(we_load_state* out) {
  if (!out) return;
  *out = we_load_state{};
  if (!E) return;
  out->average = E->loadAvg.load();
  out->worst = E->loadWorst.exchange(0);
  out->late = E->late.load();
  out->faster = E->faster.load() ? 1 : 0;
  out->period = E->period;
}

// ---- the outputs

WE_API int we_devices(we_device_info* out, int max) {
  ma_context own{};
  ma_context* ctx = nullptr;
  if (E && E->hasCtx) ctx = &E->ctx;
  else if (ma_context_init(nullptr, 0, nullptr, &own) == MA_SUCCESS) ctx = &own;
  if (!ctx) return 0;
  const auto all = outputs(ctx);
  for (int i = 0; i < (int)all.size() && i < max && out; i++) {
    std::snprintf(out[i].name, sizeof out[i].name, "%s", all[(size_t)i].name.c_str());
    out[i].channels = all[(size_t)i].channels;
    out[i].is_default = all[(size_t)i].isDefault ? 1 : 0;
  }
  if (ctx == &own) ma_context_uninit(&own);
  return (int)all.size();
}

namespace we {
// The main device again: `id` (null: the system's own), `channels` (0: its own).
bool openMain(const ma_device_id* id, ma_uint32 channels) {
  ma_device_config cfg = mainConfig(channels, (ma_uint32)E->rate);
  cfg.playback.pDeviceID = id;
  if (ma_device_init(E->hasCtx ? &E->ctx : nullptr, &cfg, &E->dev) != MA_SUCCESS) return false;
  E->devOpen = true;
  return true;
}
}  // namespace we

WE_API int we_route(const we_route_cfg* r) {
  if (!E) { lastError = "the engine is not running"; return 1; }
  const char* mName = r && r->master ? r->master : "";
  const bool split = r && r->split;
  const bool cue = r && r->cue && !split;
  const char* cName = cue ? r->cue : "";
  const bool same = cue && std::strcmp(cName, mName) == 0;
  const int mCh = r ? std::max(0, (int)r->master_ch) : 0;
  const int cCh = cue ? std::max(0, (int)r->cue_ch) : 0;
  if (!E->device) {
    // offline: what is routed is only whether the headphones are rendered
    E->cueWanted = cue || split;
    return 0;
  }
  if (!E->hasCtx) { lastError = "the sound system's devices cannot be listed here"; return 1; }
  const auto all = outputs(&E->ctx);
  auto pick = [&](const char* name) -> const Found* {
    if (name[0]) return findOutput(all, name);
    for (auto& f : all) if (f.isDefault) return &f;
    return nullptr;
  };
  const Found* mf = pick(mName);
  if (mName[0] && !mf) { lastError = std::string("no output called \"") + mName + "\""; return 2; }
  const Found* cf = cue && !same ? pick(cName) : nullptr;
  if (cue && !same && cName[0] && !cf) { lastError = std::string("no output called \"") + cName + "\""; return 2; }
  const int needMain = std::max(mCh + 2, same ? cCh + 2 : 0);
  const int needCue = cue && !same ? cCh + 2 : 0;
  auto narrow = [&](const Found* f, int need) {
    return need > 2 && f && f->channels > 0 && f->channels < need;
  };
  if (narrow(mf, needMain)) { lastError = mf->name + " has " + std::to_string(mf->channels) + " channels, not " + std::to_string(needMain); return 3; }
  if (narrow(cf, needCue)) { lastError = cf->name + " has " + std::to_string(cf->channels) + " channels, not " + std::to_string(needCue); return 3; }

  E->rerouting = true;
  if (E->devOpen) { ma_device_uninit(&E->dev); E->devOpen = false; }
  if (E->hasCueDev) { ma_device_uninit(&E->cueDev); E->hasCueDev = false; }
  E->outCh = 2; E->masterCh = 0; E->cueCh = -1; E->splitCue = false;
  int result = 0;
  bool ok = openMain(mName[0] && mf ? &mf->id : nullptr, needMain > 2 ? 0 : 2);
  if (ok && (int)E->dev.playback.channels < needMain) {
    lastError = "the output opened with " + std::to_string(E->dev.playback.channels) + " channels, not " + std::to_string(needMain);
    ma_device_uninit(&E->dev); E->devOpen = false; ok = false;
  } else if (!ok) {
    lastError = "the output would not open";
  }
  if (ok) {
    E->outCh = (int)E->dev.playback.channels;
    E->masterCh = mCh;
    E->cueCh = same ? cCh : -1;
    E->splitCue = split;
  } else {
    // back on the system's own, stereo, as at the start
    result = 4;
    if (!openMain(nullptr, 2)) { E->rerouting = false; E->lost = 1; return 5; }
    E->outCh = (int)E->dev.playback.channels;
  }
  if (ok && cue && !same) {
    ma_device_config cfg = ma_device_config_init(ma_device_type_playback);
    cfg.playback.format = ma_format_f32;
    cfg.playback.channels = needCue > 2 ? 0 : 2;
    cfg.playback.pDeviceID = cName[0] && cf ? &cf->id : nullptr;
    cfg.sampleRate = (ma_uint32)E->rate;
    cfg.dataCallback = cueCallback;
    cfg.notificationCallback = notified;
    cfg.noClip = MA_TRUE;
    if (E->period > 0) { cfg.periodSizeInFrames = (ma_uint32)E->period; cfg.performanceProfile = ma_performance_profile_low_latency; }
    if (ma_device_init(&E->ctx, &cfg, &E->cueDev) != MA_SUCCESS) {
      lastError = "the headphones' output would not open"; result = 6;
    } else if ((int)E->cueDev.playback.channels < needCue) {
      lastError = "the headphones' output opened with " + std::to_string(E->cueDev.playback.channels) + " channels"; result = 6;
      ma_device_uninit(&E->cueDev);
    } else {
      E->hasCueDev = true;
      E->cueDevCh = (int)E->cueDev.playback.channels;
      E->cueDevAt = cCh;
      const int64_t mp = (int64_t)E->dev.playback.internalPeriodSizeInFrames, cp = (int64_t)E->cueDev.playback.internalPeriodSizeInFrames;
      E->ring.target = std::max<int64_t>(mp, cp) * 3 + 512;
      E->ring.primed = false;
    }
  }
  E->cueWanted = (ok && (same || split)) || E->hasCueDev;
  E->latency = (double)(E->dev.playback.internalPeriodSizeInFrames * E->dev.playback.internalPeriods) / E->rate;
  E->lost = 0; E->cueLost = 0;
  if (ma_device_start(&E->dev) != MA_SUCCESS) { lastError = "the output would not start"; result = result ? result : 7; E->lost = 1; }
  if (E->hasCueDev && ma_device_start(&E->cueDev) != MA_SUCCESS) { lastError = "the headphones' output would not start"; result = result ? result : 6; E->cueLost = 1; }
  E->rerouting = false;
  return result;
}

WE_API void we_route_read(we_route_state* out) {
  if (!out) return;
  *out = we_route_state{};
  if (!E) return;
  out->channels = E->devOpen ? E->outCh : 0;
  out->cue = E->splitCue ? 1 : E->cueCh >= 0 ? 2 : E->hasCueDev ? 3 : 0;
  out->cue_channels = E->hasCueDev ? E->cueDevCh : 0;
  out->lost = E->lost.load();
  out->cue_lost = E->cueLost.load();
  out->gaps = E->ring.gaps.load();
}

WE_API void we_deck_cue(int deck, float gain, double ramp) { Cmd c{kCue}; c.deck = deck; c.f0 = gain; c.d0 = ramp; push(c); }
WE_API void we_cue_mix(float mix, float level) { Cmd c{kCueMix}; c.f0 = std::clamp(mix, 0.f, 1.f); c.f1 = std::max(0.f, level); push(c); }

WE_API void we_render_cue(float* out, float* cue, int frames) {
  if (!E || E->device) return;
  if (E->revoice) { E->revoice = false; revoiceAll(); }
  renderAll(out, frames, nullptr, 0, cue);
  tapMeasure();
  freeRetired();
}

WE_API void we_render(float* out, int frames, float** decks) {
  if (!E || E->device) return;
  if (E->revoice) { E->revoice = false; revoiceAll(); }
  renderAll(out, frames, decks);
  tapMeasure();
  freeRetired();
}

WE_API int we_source_new(int channels, int64_t hint) {
  if (!E || (channels != 1 && channels != 2 && channels != 6)) return 0;
  freeRetired();
  const int64_t most = std::max<int64_t>(hint * 2, (int64_t)E->rate * 3 * 3600);
  auto* s = new Source(channels, most);
  std::lock_guard<std::mutex> g(E->srcLock);
  E->sources.push_back(s);
  return (int)E->sources.size() - 1;
}

WE_API int we_source_append(int id, const int16_t* pcm, int64_t frames) {
  if (!E) return -1;
  Source* s = nullptr;
  { std::lock_guard<std::mutex> g(E->srcLock); if (id > 0 && id < (int)E->sources.size()) s = E->sources[(size_t)id]; }
  if (!s) return -1;
  int64_t at = s->frames.load();
  int64_t done = 0;
  while (done < frames) {
    const size_t c = (size_t)(at >> kChunkBits);
    if (c >= s->chunks.size()) return -1;
    if (!s->chunks[c]) s->chunks[c] = new (std::nothrow) int16_t[(size_t)kChunk * (size_t)s->channels];
    if (!s->chunks[c]) return -1;
    const int64_t room = kChunk - (at & (kChunk - 1));
    const int64_t n = std::min(room, frames - done);
    std::memcpy(s->chunks[c] + (at & (kChunk - 1)) * s->channels, pcm + done * s->channels, (size_t)(n * s->channels) * sizeof(int16_t));
    at += n; done += n;
    s->frames.store(at, std::memory_order_release);
  }
  return 0;
}

WE_API void we_source_done(int id) {
  if (!E) return;
  std::lock_guard<std::mutex> g(E->srcLock);
  if (id > 0 && id < (int)E->sources.size() && E->sources[(size_t)id]) E->sources[(size_t)id]->done = true;
}

WE_API int64_t we_source_frames(int id) {
  if (!E) return 0;
  std::lock_guard<std::mutex> g(E->srcLock);
  if (id > 0 && id < (int)E->sources.size() && E->sources[(size_t)id]) return E->sources[(size_t)id]->frames.load();
  return 0;
}

WE_API void we_source_free(int id) { Cmd c{kFreeSource}; c.i0 = id; push(c); freeRetired(); }

WE_API void we_deck_source(int deck, int slot, int source) {
  if (slot < 0 || slot >= WE_SOURCES) return;
  Cmd c{kSource}; c.deck = deck; c.i0 = slot; c.i1 = source; push(c);
}
WE_API void we_deck_source_gain(int deck, int slot, float gain, float drums, float rest, float vocals, double ramp) {
  if (slot < 0 || slot >= WE_SOURCES) return;
  Cmd c{kSourceGain}; c.deck = deck; c.i0 = slot; c.f0 = gain; c.f1 = drums; c.f2 = rest; c.f3 = vocals; c.d0 = ramp; push(c);
}
WE_API void we_deck_play(int deck, int playing) { Cmd c{kPlay}; c.deck = deck; c.i0 = playing; push(c); }
WE_API void we_deck_seek(int deck, double t) { Cmd c{kSeek}; c.deck = deck; c.d0 = t; push(c); }
WE_API void we_deck_rate(int deck, double rate) { Cmd c{kRate}; c.deck = deck; c.d0 = rate; push(c); }
WE_API void we_deck_bend(int deck, double f) { Cmd c{kBend}; c.deck = deck; c.d0 = f; push(c); }
WE_API void we_deck_keylock(int deck, int on) { Cmd c{kKeylock}; c.deck = deck; c.i0 = on; push(c); }
WE_API void we_deck_scratch(int deck, int on) { Cmd c{kScratch}; c.deck = deck; c.i0 = on; push(c); }
WE_API void we_deck_scratch_by(int deck, double seconds) { Cmd c{kScratchBy}; c.deck = deck; c.d0 = seconds; push(c); }
WE_API void we_deck_shift(int deck, double semis) { Cmd c{kShift}; c.deck = deck; c.d0 = semis; push(c); }
WE_API void we_deck_beats(int deck, const double* times, int count) {
  Cmd c{kBeats}; c.deck = deck;
  c.beats = count >= 2 ? new std::vector<double>(times, times + count) : nullptr;
  push(c); freeRetired();
}
WE_API void we_deck_sync(int deck, int master, int every, double offset) {
  Cmd c{kSync}; c.deck = deck; c.i0 = master; c.i1 = every; c.d0 = offset; push(c);
}
WE_API void we_deck_bar_one(int deck, int beat) { Cmd c{kBarOne}; c.deck = deck; c.i0 = beat; push(c); }
WE_API void we_deck_start(int deck, int master, int every, double at, double offset) {
  Cmd c{kStart}; c.deck = deck; c.i0 = master; c.i1 = every; c.d1 = at; c.d0 = offset; push(c);
}
WE_API void we_deck_sync_octave(int deck, double octave) { Cmd c{kSyncOctave}; c.deck = deck; c.d0 = octave; push(c); }
WE_API void we_deck_sync_offset(int deck, double offset) { Cmd c{kSyncOffset}; c.deck = deck; c.d0 = offset; push(c); }
WE_API void we_deck_align(int deck, int master, int every, double offset) {
  Cmd c{kAlign}; c.deck = deck; c.i0 = master; c.i1 = every; c.d0 = offset; push(c);
}
WE_API void we_deck_loop(int deck, double a, double b) { Cmd c{kLoop}; c.deck = deck; c.d0 = a; c.d1 = b; push(c); }
WE_API void we_deck_loop_beats(int deck, double beats, int bar) {
  Cmd c{kLoopBeats}; c.deck = deck; c.d1 = beats; c.i0 = bar; push(c);
}
WE_API void we_deck_level(int deck, float gain, double ramp) { Cmd c{kLevel}; c.deck = deck; c.f0 = gain; c.d0 = ramp; push(c); }
WE_API void we_deck_eq(int deck, float low, float mid, float high, double ramp) {
  Cmd c{kEq}; c.deck = deck; c.f0 = low; c.f1 = mid; c.f2 = high; c.d0 = ramp; push(c);
}
WE_API void we_deck_filter(int deck, float knob) { Cmd c{kFilter}; c.deck = deck; c.f0 = knob; push(c); }
WE_API void we_deck_gate(int deck, float depth, double period, double origin) {
  Cmd c{kGate}; c.deck = deck; c.f0 = depth; c.d1 = period; c.d2 = origin; push(c);
}
WE_API void we_deck_echo(int deck, float send, float dry, double beat) {
  Cmd c{kEcho}; c.deck = deck; c.f0 = send; c.f1 = dry; c.d1 = beat; push(c);
}
WE_API void we_deck_brake(int deck, double seconds) { Cmd c{kBrake}; c.deck = deck; c.d0 = seconds; push(c); }
WE_API void we_beat_fx(int unit, int kind, int on, float level, double beats, float param, int target, int tempo_deck, double bpm) {
  Cmd c{kBeatFx}; c.i0 = unit; c.i1 = (kind & 0xFF) | (tempo_deck << 8); c.i2 = on; c.f0 = level; c.f1 = param; c.d0 = beats; c.deck = target; c.d1 = bpm; push(c);
}
WE_API void we_release_fx(int unit, int kind, int hold, double beats) {
  Cmd c{kReleaseFx}; c.i0 = unit; c.i1 = kind; c.i2 = hold; c.d0 = beats; push(c);
}
WE_API void we_deck_slip(int deck, int on) { Cmd c{kSlip}; c.deck = deck; c.i0 = on; push(c); }
WE_API void we_deck_slip_loop(int deck, int hold) { Cmd c{kSlipLoop}; c.deck = deck; c.i0 = hold; push(c); }
WE_API void we_record(int on) {
  if (!E) return;
  if (on) { E->recRead.store(E->recWritten.load()); E->recDropped.store(0); }
  E->recOn.store(on != 0);
}
WE_API int64_t we_record_read(float* out, int64_t max_frames, int64_t* dropped) {
  if (!E || E->recRing.empty()) return 0;
  const int64_t cap = (int64_t)E->recRing.size() / 2;
  const int64_t w = E->recWritten.load(std::memory_order_acquire), r = E->recRead.load(std::memory_order_relaxed);
  const int64_t n = std::min(w - r, max_frames);
  for (int64_t k = 0; k < n; k++) {
    const size_t at = (size_t)((r + k) % cap) * 2;
    out[k * 2] = E->recRing[at]; out[k * 2 + 1] = E->recRing[at + 1];
  }
  E->recRead.store(r + n, std::memory_order_release);
  if (dropped) *dropped = E->recDropped.load();
  return n;
}
WE_API void we_color_fx(int deck, int kind, float knob, float param) {
  Cmd c{kColorFx}; c.deck = deck; c.i0 = kind; c.f0 = knob; c.f1 = param; push(c);
}
WE_API void we_master_level(float gain) { Cmd c{kMaster}; c.f0 = gain; push(c); }
WE_API void we_master_eq(int enabled, const float* gains_db, float preamp_db) {
  for (int i = 0; i < MasterEq::kBands; i++) { Cmd c{kMasterEq}; c.i0 = i; c.f0 = std::clamp(gains_db[i], -15.0f, 15.0f); push(c); }
  Cmd c{kMasterEq}; c.i0 = -1; c.i1 = enabled; c.f0 = std::clamp(preamp_db, -15.0f, 15.0f); push(c);
}

WE_API void we_pad_play(int slot, int source, double at, double from, double to, int loop, float gain) {
  Cmd c{kPadPlay}; c.i0 = slot; c.i1 = source; c.i2 = loop; c.d0 = at; c.d1 = from; c.d2 = to; c.f0 = gain; push(c);
}
WE_API void we_pad_stop(int slot, double fade) { Cmd c{kPadStop}; c.i0 = slot; c.d0 = fade; push(c); }
WE_API void we_pad_gain(int slot, float gain, double ramp) { Cmd c{kPadGain}; c.i0 = slot; c.f0 = gain; c.d0 = ramp; push(c); }
WE_API void we_pads_level(float gain, double ramp) { Cmd c{kPadsLevel}; c.f0 = gain; c.d0 = ramp; push(c); }
WE_API int we_pad_playing(int slot, double* at) {
  if (!E || slot < 0 || slot >= WE_PADS) return 0;
  if (at) *at = E->padPos[slot].load(std::memory_order_relaxed);
  return E->padOn[slot].load(std::memory_order_relaxed);
}

WE_API void we_deck_read(int deck, we_deck_state* out) {
  if (!E || deck < 0 || deck >= WE_DECKS || !out) return;
  State& st = E->states[(size_t)deck];
  for (int tries = 0; tries < 1000; tries++) {
    const uint32_t a = st.seq.load(std::memory_order_acquire);
    if (a & 1) continue;
    we_deck_state copy = st.s;
    const uint32_t b = st.seq.load(std::memory_order_acquire);
    if (a == b) {
      *out = copy;
      // peaks are "since the last read"
      st.s.peak_l = st.s.peak_r = 0;
      return;
    }
  }
}

WE_API int we_features(int bus, double from, double to, we_features_state* out) {
  if (!out) return 0;
  *out = we_features_state{};
  if (!E || bus < 0 || bus >= kBuses) return 0;
  Tap& t = E->tap;
  t.asked.store(now(), std::memory_order_relaxed);
  const int64_t count = t.rowCount[(size_t)bus].load(std::memory_order_acquire);
  bool have = false;
  int inSpan = 0;
  for (int64_t i = count - 1; i >= 0 && i > count - kRows + 8; i--) {
    RowSlot& slot = t.rows[(size_t)bus][(size_t)(i % kRows)];
    FeatureRow r;
    bool ok = false;
    for (int tries = 0; tries < 100 && !ok; tries++) {
      const uint32_t a = slot.seq.load(std::memory_order_acquire);
      if (a & 1) continue;
      r = slot.r;
      ok = slot.seq.load(std::memory_order_acquire) == a;
    }
    if (!ok || r.at > to) continue;
    if (!have) {
      // The latest heard by `to`: the levels and the spectrum.
      have = true;
      out->at = r.at;
      out->sub = r.sub; out->low = r.low; out->mid = r.mid; out->high = r.high; out->air = r.air;
      out->rms = r.rms;
      std::copy(std::begin(r.spectrum), std::end(r.spectrum), out->spectrum);
      out->kick = r.kick; out->snare = r.snare; out->hat = r.hat; out->onset = r.onset; out->peak = r.peak;
    }
    if (r.at <= from) break;
    // The hits: the most of each over the span, so one between two reads is seen.
    inSpan++;
    out->kick = std::max(out->kick, r.kick); out->snare = std::max(out->snare, r.snare);
    out->hat = std::max(out->hat, r.hat); out->onset = std::max(out->onset, r.onset);
    out->peak = std::max(out->peak, r.peak);
  }
  out->rows = inSpan;
  return have ? 1 : 0;
}

WE_API int we_scope(int bus, double at, float* out, int n) {
  if (!E || !out || n <= 0 || bus < 0 || bus >= kBuses || n > kTap / 4) return 0;
  Tap& t = E->tap;
  t.asked.store(now(), std::memory_order_relaxed);
  const int64_t count = t.blockCount.load(std::memory_order_acquire);
  const int64_t w = t.written.load(std::memory_order_acquire);
  if (count == 0) return 0;
  // The block heard at `at`, newest first.
  int64_t frame = -1;
  for (int64_t i = count - 1; i >= 0 && i > count - kBlockTimes + 8; i--) {
    const BlockTime& b = t.blocks[(size_t)(i % kBlockTimes)];
    const double bat = b.at.load(std::memory_order_relaxed);
    if (bat <= at) { frame = b.frame.load(std::memory_order_relaxed) + (int64_t)((at - bat - busDelay(bus)) * E->rate); break; }
  }
  if (frame < 0) return 0;
  frame = std::min(frame, w);
  const int64_t first = frame - n;
  if (first < 0 || first < w - kTap + 4096) return 0;
  const float* ring = t.ring[(size_t)bus].data();
  for (int k = 0; k < n; k++) out[k] = ring[(size_t)((first + k) & (kTap - 1))];
  return n;
}

WE_API int we_deck_waiting(int deck) {
  return E && deck >= 0 && deck < WE_DECKS ? E->starved[(size_t)deck].load(std::memory_order_acquire) : 0;
}

WE_API double we_deck_pace(int deck) {
  if (we_deck_waiting(deck)) return E->pace[(size_t)deck].load(std::memory_order_relaxed);
  we_deck_state s{};
  we_deck_read(deck, &s);
  return s.rate;
}

WE_API double we_deck_position(int deck) {
  we_deck_state s{};
  we_deck_read(deck, &s);
  if (s.rate == 0) return s.heard;
  return std::max(0.0, s.heard + (now() - s.at) * s.rate);
}

}  // extern "C"
