// WetOwl's native stage: the show drawn in OpenGL ES 3 at full resolution, in
// floating point, on a thread and a GL context of its own (see stage.cpp; why:
// ~/.claude/plans/wetowl-show-v2.md, M2).
//
// One stage per process. It draws either
//   - into textures a Flutter view shows (ws_attach_current, from the thread whose
//     GL context the textures must be shared with — Flutter's raster thread, from an
//     FlTextureGL's populate), or
//   - with no window at all (ws_attach_headless: a bench, an offline render).
//
// The scenes are the Flutter stage's own .frag files (app/shaders/show/), read from a
// directory and fitted to GLSL ES on load; a file changed on disk is compiled again
// on the next frame.
#pragma once
#include <stdint.h>

#ifdef _WIN32
#define WS_API __declspec(dllexport)
#else
#define WS_API __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

// The common block every scene reads, in the order of shaders/show/common.glsl:
// uResolution (2, filled in by the stage) then uTime .. uBarIndex.
#define WS_COMMON 37

// Where the scene shaders are. Call before attaching.
WS_API void ws_shaders(const char* dir);

// Draws into textures shared with the EGL context current on the calling thread.
// Returns 0, or an error number (ws_error says what).
WS_API int ws_attach_current(void);
// Draws with no window, on EGL device `device` (-1: the default display). Returns
// 0 or an error number.
WS_API int ws_attach_headless(int device);
// Windows: draws through ANGLE (libEGL.dll and libGLESv2.dll beside the app: OpenGL
// ES 3 on Direct3D 11) in a context of its own, and hands each finished frame over
// as a Direct3D texture shared by handle (ws_share), for the view's own Direct3D to
// open — or, where the card will not share, as pixels (ws_pixels). Returns 0 or an
// error number; elsewhere 5.
WS_API int ws_attach_shared(void);
// What this build and this attach have, as bits: 1 MilkDrop in the stage's own
// context (ws_milk; without it the helper's frames go up as the texture named
// "milk", ws_dance_texture); 2 frames shared by Direct3D handle; 4 frames as pixels;
// 8 ws_treat; 16 sims by name (`@sim:<name>`); 32 the veins (`@slime`, fx.h: their
// rules a frame through ws_words); 64 the slit-scan (ws_treat mode 9); 128 ws_mosh;
// 256 ws_ghosts, ws_slit and ws_adapt; 512 @fluid; 1024 scenes sampling the camera, its
// motion, the cover, their own last picture; 2048 the birds (kMesh, kPostFx); 4096
// ws_mosh_hold; 8192 the splat room.
WS_API int ws_features(void);
WS_API const char* ws_error(void);
WS_API void ws_stop(void);

// The picture's size in pixels; the working passes are drawn at `scale` of it.
WS_API void ws_size(int width, int height, float scale);
// Frames a second the thread aims at (0: as fast as it can, for a bench).
WS_API void ws_rate(float fps);
// The scene by name (its .frag), and how the stage finishes it.
WS_API void ws_scene(const char* name);
WS_API void ws_post(float trails, float bloom, float vignette, float grain, float tone, float fringe);
// The scene being left and how far across to the one on (1: none), with its knobs
// (uM1..4); null for none.
WS_API void ws_from(const char* name, float k, const float* knobs);
// White over everything (the strobe, the hands' hit), the blackout, and the frame
// held (the particles stop; the shaders' clock does not).
WS_API void ws_flash(float white, float black, int freeze);
// The palette: primary, secondary, accent, RGB 0..1 each.
WS_API void ws_palette(const float* rgb9);
// The particle systems over the scene, by kind, comma-separated ("sparks,dust").
WS_API void ws_particles(const char* kinds);
// The trails' recipe (feedback.frag): decay zoom rotate tint tintR tintG tintB fold
// warp hueTurn shiftX shiftY; n < 12 is the stage's own defaults.
WS_API void ws_trails(const float* recipe, int n);
// The dancers (dance.h), drawn where the scene is "@dance": a mesh (returns its id),
// its skin (RGBA, top row first), a texture by name (the glyphs), and the frame's
// list of commands (lib/src/ui/show/show_dance_surface.dart writes them).
WS_API int ws_dance_mesh(int positions, const float* pos, const float* nrm, const uint8_t* bones, const uint8_t* weights,
                         int corners, const float* uv, const uint16_t* src, int tris, const uint16_t* idx);
WS_API void ws_dance_skin(int mesh, int width, int height, const uint8_t* rgba);
WS_API void ws_dance_texture(const char* name, int width, int height, const uint8_t* rgba, int flipRows);
WS_API void ws_dance_frame(const float* commands, int n);
// The splat room (splat.h) the dancers' list draws with kSplat: a 3DGS .ply read on a
// thread of its own (an empty path: none), and how far it has got — 0 none, 1
// reading, 2 ready, -1 failed — with, into `out` (up to 13 floats): the count, the
// harmonics' degree, 1 where it was trained antialiased ("mip"), 0, then x y z at
// 5%, 50% and 95% of the solid splats. ws_features says 8192.
WS_API void ws_splat_load(const char* path);
WS_API int ws_splat_info(float* out, int n);
// The words (lib/src/ui/show/show_words.dart), drawn where the scene is "@words":
// the line's picture goes up by name (ws_dance_texture "words.t0"/"words.t1") and
// the frame's numbers come here — the floats of shaders/show/sim/words_fx.frag in the
// order the file declares them, as Flutter's setFloat(i) numbers them.
WS_API void ws_words(const float* values, int n);
// The ground under the figure (lib/src/state/show/show_rig.dart's RigGround): its
// kind (0 black 1 wash 2 milk 3 camera 4 field 5 cover 6 pulse 7 white), a field's
// shader by name (else null), how much of it, and uM1..4 for the field. MilkDrop must
// be open for a milk ground.
WS_API void ws_ground(int kind, const char* field, float dim, const float* knobs4);
// The blend (RigBlend; shaders/show/under.frag): the mix (show_combos.dart's Mix:
// 0 normal 1 add 2 screen 3 contrast), the mask (0 none 1 keyhole 2 inverted), which
// pixels are the figure (0 the alpha 254/255 band, 1 the alpha — the dancers' frame
// carries its coverage — 2 the light), and how much of the blend (0: none drawn).
WS_API void ws_blend(int mix, int mask, int coverage, float strength);
// The treatment the figure goes through before the blend (dance_fx.frag over the
// scene's picture; lib/src/ui/show/show_canvas.dart _treated), WS_TREAT floats: mode
// (0 none), cell as a share of the picture's height, ink rgb, paper rgb, tint, glyphs,
// pop, pop x, pop y, time, and the knobs weight, spacing, height, gain, size (0 is
// 1). The glyphs are the texture named "glyphs" (ws_dance_texture). ws_features says 8.
// Mode 9 is the slit-scan (fx.h's Slit): no glyphs; the cell is its shape, the tint
// flips it, the weight knob how far back it reaches, the spacing knob frames a layer.
#define WS_TREAT 19
WS_API void ws_treat(const float* p, int n);
// The kaleidoscope, before the style (shaders/show/ghosts.frag; show_rig.dart's
// RigTransform): `count` mirrors (0: none) cutting the stage into twice as many
// wedges, the one the figure lights most reflected into the rest, under the original;
// `turn` the mirrors' turn (radians),
// `line` how much of their edges shows, `differ` 0..1 how far the reflections' light
// and colour are from the original's; `blend` how they meet the original (0 normal:
// the original on top, 1 add, 2 screen, 3 contrast), `amount` 0..1 how much of them.
WS_API void ws_ghosts(int count, float differ, float turn, float line, int blend, float amount);
// The slit-scan as a transformation, before the style and the kaleidoscope: ws_treat's floats for
// mode 9 (mode 0: none). Where the style is the slit-scan already, it is that.
WS_API void ws_slit(const float* p, int n);
// Whether the working size goes down while frames come late, and back up (1, as
// ever), or stays at what ws_size asked (0).
WS_API void ws_adapt(int on);
// A datamosh from the picture on now into whatever is drawn next (fx.h): over
// `seconds`, `strength` 0..2 how far the old picture is dragged.
WS_API void ws_mosh(float seconds, float strength);
// The datamosh held, on and on over whatever is drawn (fx.h), its floats in order:
// on (0/1); how healed, 0 (all smear) .. 1 (the new picture whole); how far it is
// dragged, 0..2; how blocky, 0 (a melt) .. 1 (a codec's grain); the key frames asked
// for, a count (each one the new picture whole, smeared again from there). Taken
// whole again by itself where it goes flat, black or white.
#define WS_MOSH_HOLD 5
WS_API void ws_mosh_hold(const float* p, int n);

// The next frame's layers written out for the combination audit (tools/show-audit):
// <path>.fig (the figure, its treatment on, before the blend), <path>.ground (where a
// blend is on), <path>.out (the finished picture) — each int32 w, h then RGBA float32,
// top row first, at most 320 wide — and <path>.json (the blend's settings).
WS_API void ws_dump(const char* path);
// The common block for the next frame: values 2.. of it (uTime on), n of them.
WS_API void ws_inputs(const float* values, int n);

// The newest finished frame, for the context the stage was attached to: its texture
// name and size. Waits (on the GPU, not here) for it to be finished. 0 when there is
// none yet.
WS_API uint32_t ws_latest(int* width, int* height);
// Called (on the stage's thread) each time a frame is finished.
WS_API void ws_on_frame(void (*callback)(void* user), void* user);
// The newest finished frame as a Direct3D share handle (ws_attach_shared, features
// bit 2), finished on the GPU already, and its size; null when there is none yet.
WS_API void* ws_share(int* width, int* height);
// The newest finished frame as pixels (features bit 4): RGBA, top row first, kept
// until ws_pixels_done; null when there is none yet. The stage's thread waits on
// the next frame meanwhile, so be quick.
WS_API const uint8_t* ws_pixels(int* width, int* height);
WS_API void ws_pixels_done(void);

// MilkDrop in the stage's context: the helper's commands (native/milk/wetowl-milk.cpp
// lists them), applied on the stage's thread before its next frame. "open W H FPS
// [TEXTURES]" first. A scene samples it as uMilk.
WS_API void ws_milk(const char* line, const uint8_t* payload, int length);
// What MilkDrop said since the last ask ("preset ok NAME", "preset failed NAME: WHY"),
// a line each; the number of bytes written (0: nothing).
WS_API int ws_milk_said(char* out, int capacity);

// How it is going: frames drawn, frames a second over the last second, the
// milliseconds a frame took on the thread (with a glFinish in bench mode), the
// working size.
typedef struct {
  int64_t frames;
  float fps, frame_ms, worst_ms;
  int32_t width, height, work_width, work_height;
  int32_t float_targets;   // 1: RGBA16F working passes, 0: fell back to RGBA8
  float auto_scale;        // the share of the asked working size the thread chose
} ws_stats_t;
WS_API void ws_stats(ws_stats_t* out);

// Bench: draws n frames now, on this thread, headless only; the time each took is
// in ws_stats. The last frame's pixels into rgba (width*height*4) if not null.
WS_API int ws_bench(int frames, uint8_t* rgba);

#ifdef __cplusplus
}
#endif
