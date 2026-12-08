// A Gaussian splat room on the native stage: a 3DGS .ply (the INRIA layout — x y z,
// rot_0..3, scale_0..2, opacity, f_dc_0..2, f_rest_*) read off disk on a thread of
// its own, drawn by the dancers' camera (dance.h's kSplat, after the bodies, so the
// depth they left hides what is behind them), every splat sorted back to front each
// frame and laid over what is drawn so far.
//
// The beat changes the scan's own colours and places; it never paints over them.
// How much a splat is touched goes by its distance from the camera — near, far, all
// alike, or a ring running out from the camera — and the Dart side
// (lib/src/ui/show/show_splat.dart) says how hard, in which way, with what.
//
// What is kept per splat, in three float textures 4096 wide: the centre and the
// opacity; the covariance (six of eight floats over two texels); the colour as
// spherical harmonics, half floats, the 16 coefficients' RGB over twelve texels (a
// file of a lower degree has its rest at zero).
#pragma once
#include <GLES3/gl3.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <memory>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "glsl.h"

namespace ws {

static const char* kSplatVert = R"(#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
layout(location = 0) in uint aIndex;
uniform sampler2D uCenter;   // xyz, opacity
uniform sampler2D uCov;      // xx xy xz yy | yz zz . .
uniform sampler2D uSH;       // 16 coefficients' rgb, 12 texels
uniform int uW;
uniform mat3 uRot;           // the room turned (the scan's axes into the stage's)
uniform float uScale;        // metres a unit of the scan
uniform vec3 uOffset;        // where the scan's anchor stands
uniform mat4 uViewProj;
uniform vec3 uEye, uRight, uUp, uFwd;
uniform vec2 uViewport;      // pixels
uniform vec2 uFocal;         // pixels, x and y
uniform int uDegree;
uniform bool uMip;
uniform float uCut;
uniform int uReach;          // 0 near, 1 far, 2 a ring out from the camera, 3 all alike
uniform float uNear, uFar, uRingR, uRingW;
uniform float uKColour, uKMove;
uniform int uColourMode;     // 0 none, 1 glow, 2 hue, 3 tint
uniform int uMoveMode;       // 0 none, 1 push (away from the camera), 2 scatter, 3 swell, 4 lift
uniform vec3 uTint;
uniform float uTime;
out vec4 vColour;
out vec2 vPos;

ivec2 at(int i) { return ivec2(i % uW, i / uW); }
vec3 hash3(uint n) {
  n = (n << 13u) ^ n;
  n = n * (n * n * 15731u + 789221u) + 1376312589u;
  uvec3 k = n * uvec3(n, n * 16807u, n * 48271u);
  return vec3(k & uvec3(0x7fffffffu)) / float(0x7fffffff) * 2.0 - 1.0;
}

void off() { gl_Position = vec4(0.0, 0.0, 2.0, 1.0); vColour = vec4(0.0); vPos = vec2(0.0); }

void main() {
  int i = int(aIndex);
  vec4 c = texelFetch(uCenter, at(i), 0);
  if (c.w < uCut) { off(); return; }
  vec3 base = uRot * (c.xyz * uScale) + uOffset;
  vec3 world = base;

  // How much the beat touches this one: by its distance from the camera.
  float d = length(base - uEye);
  float w;
  if (uReach == 0) w = 1.0 - smoothstep(uNear, uFar, d);
  else if (uReach == 1) w = smoothstep(uNear, uFar, d);
  else if (uReach == 2) { float x = (d - uRingR) / max(uRingW, 1e-3); w = exp(-x * x); }
  else w = 1.0;
  float kc = uKColour * w, km = uKMove * w;

  float swell = 1.0;
  if (uMoveMode == 1) world += normalize(base - uEye) * km;
  else if (uMoveMode == 2) world += hash3(aIndex) * km;
  else if (uMoveMode == 3) swell = (1.0 + km) * (1.0 + km);
  else if (uMoveMode == 4) world.z += km * (0.6 + 0.4 * hash3(aIndex * 7u + 3u).x);

  vec3 rel = world - uEye;
  vec3 t = vec3(dot(rel, uRight), dot(rel, uUp), dot(rel, uFwd));
  if (t.z < 0.05) { off(); return; }

  vec4 c0 = texelFetch(uCov, at(i * 2), 0);
  vec4 c1 = texelFetch(uCov, at(i * 2 + 1), 0);
  mat3 S = mat3(c0.x, c0.y, c0.z, c0.y, c0.w, c1.x, c0.z, c1.x, c1.y);
  mat3 M = uRot * uScale;
  mat3 Sw = M * S * transpose(M) * swell;
  mat3 W = transpose(mat3(uRight, uUp, uFwd));
  float iz = 1.0 / t.z;
  mat3 J = mat3(uFocal.x * iz, 0.0, 0.0, 0.0, uFocal.y * iz, 0.0, -uFocal.x * t.x * iz * iz, -uFocal.y * t.y * iz * iz, 0.0);
  mat3 T = J * W;
  mat3 cov = T * Sw * transpose(T);
  float a = cov[0][0], b = cov[0][1], cc = cov[1][1];
  // The low pass every splat gets (a pixel's footprint); a scan trained with it
  // ("mip") keeps its opacity by the share of the area it gained.
  float det0 = a * cc - b * b;
  a += 0.3; cc += 0.3;
  float det1 = a * cc - b * b;
  float alpha = c.w * (uMip ? sqrt(max(det0, 0.0) / det1) : 1.0);
  if (alpha < 1.0 / 255.0) { off(); return; }
  float mid = 0.5 * (a + cc);
  float rad = length(vec2(0.5 * (a - cc), b));
  float l1 = mid + rad, l2 = max(mid - rad, 0.1);
  vec2 dv = vec2(b, l1 - a);
  vec2 v1 = dot(dv, dv) < 1e-12 ? vec2(1.0, 0.0) : normalize(dv);
  vec2 major = min(sqrt(2.0 * l1), 1024.0) * v1;
  vec2 minor = min(sqrt(2.0 * l2), 1024.0) * vec2(v1.y, -v1.x);

  // The colour as scanned: the harmonics seen from here (in the scan's own axes).
  vec3 dir = transpose(uRot) * normalize(base - uEye);
  float s[48];
  vec4 t0 = texelFetch(uSH, at(i * 12), 0);
  s[0] = t0.x; s[1] = t0.y; s[2] = t0.z; s[3] = t0.w;
  int fetch = uDegree <= 0 ? 1 : uDegree == 1 ? 3 : uDegree == 2 ? 7 : 12;
  for (int k = 1; k < 12; k++) {
    vec4 tk = k < fetch ? texelFetch(uSH, at(i * 12 + k), 0) : vec4(0.0);
    s[k * 4] = tk.x; s[k * 4 + 1] = tk.y; s[k * 4 + 2] = tk.z; s[k * 4 + 3] = tk.w;
  }
  #define C(n) vec3(s[(n) * 3], s[(n) * 3 + 1], s[(n) * 3 + 2])
  vec3 col = 0.28209479177387814 * C(0);
  if (uDegree > 0) {
    float x = dir.x, y = dir.y, z = dir.z;
    col += 0.4886025119029199 * (-y * C(1) + z * C(2) - x * C(3));
    if (uDegree > 1) {
      float xx = x * x, yy = y * y, zz = z * z;
      col += 1.0925484305920792 * x * y * C(4) - 1.0925484305920792 * y * z * C(5) + 0.31539156525252005 * (2.0 * zz - xx - yy) * C(6) -
             1.0925484305920792 * x * z * C(7) + 0.5462742152960396 * (xx - yy) * C(8);
      if (uDegree > 2) {
        col += -0.5900435899266435 * y * (3.0 * xx - yy) * C(9) + 2.890611442640554 * x * y * z * C(10) -
               0.4570457994644658 * y * (4.0 * zz - xx - yy) * C(11) + 0.3731763325901154 * z * (2.0 * zz - 3.0 * xx - 3.0 * yy) * C(12) -
               0.4570457994644658 * x * (4.0 * zz - xx - yy) * C(13) + 1.445305721320277 * z * (xx - yy) * C(14) -
               0.5900435899266435 * x * (xx - 3.0 * yy) * C(15);
      }
    }
  }
  col = max(col + 0.5, 0.0);

  // The beat on it: the scan's colour changed, never replaced.
  if (uColourMode == 1) {
    col *= 1.0 + 2.0 * kc;
  } else if (uColourMode == 2) {
    // turned about the grey axis: its light kept, its hue moved
    float th = kc * 3.14159265;
    vec3 k = vec3(0.57735);
    float cs = cos(th), sn = sin(th);
    col = col * cs + cross(k, col) * sn + k * dot(k, col) * (1.0 - cs);
    col = max(col, 0.0);
  } else if (uColourMode == 3) {
    float lum = dot(col, vec3(0.299, 0.587, 0.114));
    col = mix(col, lum * uTint * 1.6, clamp(kc, 0.0, 1.0)) * (1.0 + 0.5 * max(kc - 1.0, 0.0));
  }

  vec4 clip = uViewProj * vec4(world, 1.0);
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1)) * 4.0 - 2.0;
  vec2 ndc = clip.xy / clip.w + (corner.x * major + corner.y * minor) * 2.0 / uViewport;
  gl_Position = vec4(ndc, clip.z / clip.w, 1.0);
  vColour = vec4(col, alpha);
  vPos = corner;
}
)";

static const char* kSplatFrag = R"(#version 300 es
precision highp float;
in vec4 vColour;
in vec2 vPos;
out vec4 fragColor;
void main() {
  float A = -dot(vPos, vPos);
  if (A < -4.0) discard;
  float a = exp(A) * vColour.a;
  if (a < 1.0 / 255.0) discard;
  fragColor = vec4(vColour.rgb * a, a);
}
)";

// What a scan is, once read: counts and where it lies, for the Dart side's fit.
struct SplatInfo {
  int state = 0;   // 0 none, 1 reading, 2 ready, -1 failed
  int count = 0;
  int degree = 0;
  bool mip = false;
  float pct[9] = {};  // x y z at 5%, 50%, 95% (x5 y5 z5, x50 y50 z50, x95 y95 z95)
  std::string error;
};

class SplatRoom {
 public:
  static constexpr int kW = 4096;

  ~SplatRoom() {
    for (auto& t : loaders_)
      if (t.joinable()) t.join();
  }

  // Any thread: read [path] (empty: none) on a thread of its own.
  void load(const std::string& path) {
    int gen = 0;
    {
      std::lock_guard<std::mutex> g(lock_);
      if (path == path_ && info_.state != -1) return;
      path_ = path;
      ++generation_;
      info_ = SplatInfo{};
      info_.state = path.empty() ? 0 : 1;
      pending_.reset();
      dropCpu_ = true;
      gen = generation_;
    }
    if (path.empty()) return;
    // Not waited for here (the caller is the app's own thread): one being read still
    // finds its generation gone and keeps nothing.
    std::lock_guard<std::mutex> g(lock_);
    loaders_.emplace_back([this, path, gen] {
      auto d = std::make_unique<Data>();
      std::string err = read(path, *d);
      std::lock_guard<std::mutex> g(lock_);
      if (gen != generation_) return;
      if (!err.empty()) {
        info_.state = -1;
        info_.error = err;
        std::fprintf(stderr, "stage: the splat %s: %s\n", path.c_str(), err.c_str());
        return;
      }
      info_.state = 2;
      info_.count = d->n;
      info_.degree = d->degree;
      info_.mip = d->mip;
      std::memcpy(info_.pct, d->pct, sizeof d->pct);
      std::fprintf(stderr, "stage: the splat %s: %d splats, degree %d%s\n", path.c_str(), d->n, d->degree, d->mip ? ", mip" : "");
      pending_ = std::move(d);
    });
  }

  SplatInfo info() {
    std::lock_guard<std::mutex> g(lock_);
    return info_;
  }

  // The context was lost: names in a new one are nothing; the data is kept, to go
  // up again.
  void lost() {
    for (GLuint* t : {&texCenter_, &texCov_, &texSH_}) t[0] = 0;
    prog_ = 0;
    vao_ = vbo_ = 0;
    uploaded_ = false;
  }

  // On the stage's thread, the camera as dance.h has it (viewProj, eye, right, up,
  // forward, focal in its reference pixels, the reference size), drawn into the
  // bound target of [w]×[h] pixels. [p]: see kSplat in dance.h.
  void draw(const float* p, const float* viewProj, const float* eye, const float* right, const float* up, const float* fwd, float focal, float refW,
            float refH, int w, int h) {
    {
      std::lock_guard<std::mutex> g(lock_);
      if (dropCpu_) {
        dropCpu_ = false;
        data_.reset();
        uploaded_ = false;
      }
      if (pending_) {
        data_ = std::move(pending_);
        uploaded_ = false;
      }
    }
    if (!data_ || data_->n == 0) return;
    if (!setUp()) return;
    if (!uploaded_) upload();

    // p: rot 9 (column-major), scale, offset 3, cut, degree, reach, near, far,
    // ringR, ringW, kColour, kMove, colourMode, moveMode, tint 3, time
    const float* rot = p;
    const float scale = p[9];
    const float off[3] = {p[10], p[11], p[12]};
    const float cut = p[13];
    const int degree = std::min((int)p[14], data_->degree);

    sort(rot, scale, off, cut, eye, right, up, fwd, focal, refW, refH);
    if (visible_ == 0) return;

    glUseProgram(prog_);
    auto loc = [&](const char* n) { return glGetUniformLocation(prog_, n); };
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, texCenter_);
    glUniform1i(loc("uCenter"), 0);
    glActiveTexture(GL_TEXTURE1);
    glBindTexture(GL_TEXTURE_2D, texCov_);
    glUniform1i(loc("uCov"), 1);
    glActiveTexture(GL_TEXTURE2);
    glBindTexture(GL_TEXTURE_2D, texSH_);
    glUniform1i(loc("uSH"), 2);
    glActiveTexture(GL_TEXTURE0);
    glUniform1i(loc("uW"), kW);
    glUniformMatrix3fv(loc("uRot"), 1, GL_FALSE, rot);
    glUniform1f(loc("uScale"), scale);
    glUniform3fv(loc("uOffset"), 1, off);
    glUniformMatrix4fv(loc("uViewProj"), 1, GL_FALSE, viewProj);
    glUniform3fv(loc("uEye"), 1, eye);
    glUniform3fv(loc("uRight"), 1, right);
    glUniform3fv(loc("uUp"), 1, up);
    glUniform3fv(loc("uFwd"), 1, fwd);
    glUniform2f(loc("uViewport"), (float)w, (float)h);
    glUniform2f(loc("uFocal"), focal * w / refW, focal * h / refH);
    glUniform1i(loc("uDegree"), degree);
    glUniform1i(loc("uMip"), data_->mip ? 1 : 0);
    glUniform1f(loc("uCut"), cut);
    glUniform1i(loc("uReach"), (int)p[15]);
    glUniform1f(loc("uNear"), p[16]);
    glUniform1f(loc("uFar"), p[17]);
    glUniform1f(loc("uRingR"), p[18]);
    glUniform1f(loc("uRingW"), p[19]);
    glUniform1f(loc("uKColour"), p[20]);
    glUniform1f(loc("uKMove"), p[21]);
    glUniform1i(loc("uColourMode"), (int)p[22]);
    glUniform1i(loc("uMoveMode"), (int)p[23]);
    glUniform3f(loc("uTint"), p[24], p[25], p[26]);
    glUniform1f(loc("uTime"), p[27]);

    // Over what is there (the bodies, their depth kept): back to front, the depth
    // tested and not written — a body hides what is behind it, and what is in front
    // of a body lies over it.
    glEnable(GL_DEPTH_TEST);
    glDepthFunc(GL_LESS);
    glDepthMask(GL_FALSE);
    glDisable(GL_CULL_FACE);
    glEnable(GL_BLEND);
    glBlendEquation(GL_FUNC_ADD);
    glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
    glBindVertexArray(vao_);
    glBindBuffer(GL_ARRAY_BUFFER, vbo_);
    glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)visible_ * 4, order_.data(), GL_STREAM_DRAW);
    glDrawArraysInstanced(GL_TRIANGLE_STRIP, 0, 4, visible_);
    glBindVertexArray(0);
    glDepthMask(GL_TRUE);
    glDisable(GL_DEPTH_TEST);
  }

  static constexpr int kParams = 28;

 private:
  struct Data {
    int n = 0, degree = 0;
    bool mip = false;
    std::vector<float> center;  // 4 a splat, padded to the texture's rows
    std::vector<float> cov;     // 8 a splat
    std::vector<uint16_t> sh;   // 48 a splat
    float pct[9] = {};
  };

  static uint16_t half(float f) {
    uint32_t x;
    std::memcpy(&x, &f, 4);
    const uint32_t sign = (x >> 16) & 0x8000;
    int32_t e = (int32_t)((x >> 23) & 0xff) - 127 + 15;
    uint32_t m = x & 0x7fffff;
    if (e <= 0) {
      if (e < -10) return (uint16_t)sign;
      m = (m | 0x800000) >> (1 - e);
      return (uint16_t)(sign | ((m + 0x1000) >> 13));
    }
    if (e >= 31) return (uint16_t)(sign | 0x7bff);  // the largest, not infinity
    uint32_t hm = (m + 0x1000) >> 13;
    if (hm & 0x400) { hm = 0; e++; if (e >= 31) return (uint16_t)(sign | 0x7bff); }
    return (uint16_t)(sign | ((uint32_t)e << 10) | hm);
  }

  // The .ply into [d]; an error in words, or empty.
  static std::string read(const std::string& path, Data& d) {
    // UTF-8 from Dart: a wide path on Windows, where a narrow one is the code page's.
    std::ifstream f(std::filesystem::u8path(path), std::ios::binary);
    if (!f) return "cannot open the file";
    std::string line;
    if (!std::getline(f, line) || line.rfind("ply", 0) != 0) return "not a .ply";
    int n = -1;
    bool inVertex = false, binaryLE = false, others = false;
    std::vector<std::pair<std::string, int>> props;  // name, size in bytes (0: unsupported)
    while (std::getline(f, line)) {
      if (!line.empty() && line.back() == '\r') line.pop_back();
      std::istringstream ss(line);
      std::string w;
      ss >> w;
      if (w == "format") {
        std::string fmt;
        ss >> fmt;
        binaryLE = fmt == "binary_little_endian";
      } else if (w == "comment") {
        if (line.find("SplatRenderMode") != std::string::npos && line.find("mip") != std::string::npos) d.mip = true;
      } else if (w == "element") {
        std::string name;
        long long count = 0;
        ss >> name >> count;
        inVertex = name == "vertex";
        if (inVertex) n = (int)count;
        else if (n < 0) others = true;  // an element before the splats (a compressed file's chunks)
      } else if (w == "property" && inVertex) {
        std::string type, name;
        ss >> type >> name;
        const int size = type == "float" || type == "float32" ? 4 : type == "double" || type == "float64" ? -8 : type == "uchar" || type == "uint8" ? -1 : 0;
        props.push_back({name, size});
      } else if (w == "end_header") {
        break;
      }
    }
    if (!binaryLE) return "only binary little-endian .ply files are read";
    if (others) return "a compressed .ply (export it uncompressed)";
    if (n <= 0) return "no splats in it";
    if (n > 6000000) return "more than six million splats";
    auto idx = [&](const std::string& name) {
      for (size_t i = 0; i < props.size(); i++)
        if (props[i].first == name) return (int)i;
      return -1;
    };
    std::vector<size_t> offs(props.size());
    size_t stride = 0;
    for (size_t i = 0; i < props.size(); i++) {
      offs[i] = stride;
      const int s = props[i].second;
      if (s == 0) return "a property of a type it cannot read: " + props[i].first;
      stride += (size_t)std::abs(s);
    }
    const int ix = idx("x"), iy = idx("y"), iz = idx("z"), io = idx("opacity");
    const int is0 = idx("scale_0"), ir0 = idx("rot_0"), idc = idx("f_dc_0");
    if (ix < 0 || iy < 0 || iz < 0 || io < 0 || is0 < 0 || ir0 < 0 || idc < 0) return "not a Gaussian splat (no x/y/z, opacity, scale, rot, f_dc)";
    int rest = 0;
    while (idx("f_rest_" + std::to_string(rest)) >= 0) rest++;
    const int per = rest / 3;  // coefficients a channel past the first
    d.degree = per >= 15 ? 3 : per >= 8 ? 2 : per >= 3 ? 1 : 0;
    const int ir = rest > 0 ? idx("f_rest_0") : -1;

    std::vector<uint8_t> raw((size_t)n * stride);
    f.read(reinterpret_cast<char*>(raw.data()), (std::streamsize)raw.size());
    if ((size_t)f.gcount() != raw.size()) return "the file ends early";

    auto get = [&](const uint8_t* r, int i) -> float {
      const int s = props[(size_t)i].second;
      const uint8_t* q = r + offs[(size_t)i];
      if (s == 4) { float v; std::memcpy(&v, q, 4); return v; }
      if (s == -8) { double v; std::memcpy(&v, q, 8); return (float)v; }
      return *q / 255.0f;
    };
    auto consecutive = [&](int first, int k) {
      for (int j = 0; j < k; j++)
        if (first + j >= (int)props.size()) return false;
      return true;
    };
    if (!consecutive(is0, 3) || !consecutive(ir0, 4) || !consecutive(idc, 3)) return "its scale, rot or f_dc are not in order";

    d.n = n;
    const size_t rows1 = ((size_t)n + kW - 1) / kW, rows2 = ((size_t)n * 2 + kW - 1) / kW, rows12 = ((size_t)n * 12 + kW - 1) / kW;
    d.center.assign(rows1 * kW * 4, 0.0f);
    d.cov.assign(rows2 * kW * 4, 0.0f);
    d.sh.assign(rows12 * kW * 4, 0);
    for (int k = 0; k < n; k++) {
      const uint8_t* r = raw.data() + (size_t)k * stride;
      float* c = &d.center[(size_t)k * 4];
      c[0] = get(r, ix); c[1] = get(r, iy); c[2] = get(r, iz);
      c[3] = 1.0f / (1.0f + std::exp(-get(r, io)));
      const float sx = std::exp(get(r, is0)), sy = std::exp(get(r, is0 + 1)), sz = std::exp(get(r, is0 + 2));
      float qw = get(r, ir0), qx = get(r, ir0 + 1), qy = get(r, ir0 + 2), qz = get(r, ir0 + 3);
      const float ql = std::sqrt(qw * qw + qx * qx + qy * qy + qz * qz);
      if (ql > 1e-12f) { qw /= ql; qx /= ql; qy /= ql; qz /= ql; } else { qw = 1; qx = qy = qz = 0; }
      // R from the quaternion (w first), then Σ = R S Sᵀ Rᵀ
      const float R[3][3] = {
          {1 - 2 * (qy * qy + qz * qz), 2 * (qx * qy - qw * qz), 2 * (qx * qz + qw * qy)},
          {2 * (qx * qy + qw * qz), 1 - 2 * (qx * qx + qz * qz), 2 * (qy * qz - qw * qx)},
          {2 * (qx * qz - qw * qy), 2 * (qy * qz + qw * qx), 1 - 2 * (qx * qx + qy * qy)},
      };
      const float s2[3] = {sx * sx, sy * sy, sz * sz};
      float S[3][3];
      for (int a = 0; a < 3; a++)
        for (int b = 0; b < 3; b++) S[a][b] = R[a][0] * R[b][0] * s2[0] + R[a][1] * R[b][1] * s2[1] + R[a][2] * R[b][2] * s2[2];
      float* v = &d.cov[(size_t)k * 8];
      v[0] = S[0][0]; v[1] = S[0][1]; v[2] = S[0][2]; v[3] = S[1][1]; v[4] = S[1][2]; v[5] = S[2][2];
      uint16_t* h = &d.sh[(size_t)k * 48];
      for (int ch = 0; ch < 3; ch++) h[ch] = half(get(r, idc + ch));
      for (int j = 1; j < 16; j++)
        for (int ch = 0; ch < 3; ch++) h[j * 3 + ch] = j - 1 < per && ir >= 0 ? half(get(r, ir + ch * per + (j - 1))) : 0;
    }
    // Where it lies, by the splats that are there (the faint haze left out where
    // enough are solid): 5%, 50%, 95% along each axis.
    std::vector<int> keep;
    keep.reserve((size_t)n);
    for (int k = 0; k < n; k++)
      if (d.center[(size_t)k * 4 + 3] > 0.3f) keep.push_back(k);
    if (keep.size() < 1000) {
      keep.clear();
      for (int k = 0; k < n; k++) keep.push_back(k);
    }
    std::vector<float> axis(keep.size());
    for (int a = 0; a < 3; a++) {
      for (size_t j = 0; j < keep.size(); j++) axis[j] = d.center[(size_t)keep[j] * 4 + a];
      const float qs[3] = {0.05f, 0.5f, 0.95f};
      for (int q = 0; q < 3; q++) {
        const size_t at = std::min(axis.size() - 1, (size_t)(qs[q] * (float)(axis.size() - 1)));
        std::nth_element(axis.begin(), axis.begin() + (long)at, axis.end());
        d.pct[q * 3 + a] = axis[at];
      }
    }
    return "";
  }

  bool setUp() {
    if (prog_) return true;
    std::string err;
    prog_ = glsl::link(kSplatVert, kSplatFrag, err);
    if (!prog_) {
      if (!failed_) std::fprintf(stderr, "stage: the splat's shaders: %s\n", err.c_str());
      failed_ = true;
      return false;
    }
    glGenVertexArrays(1, &vao_);
    glGenBuffers(1, &vbo_);
    glBindVertexArray(vao_);
    glBindBuffer(GL_ARRAY_BUFFER, vbo_);
    glEnableVertexAttribArray(0);
    glVertexAttribIPointer(0, 1, GL_UNSIGNED_INT, 4, (void*)0);
    glVertexAttribDivisor(0, 1);
    glBindVertexArray(0);
    return true;
  }

  static void tex(GLuint& t, GLenum internal, GLenum type, int rows, const void* data) {
    if (!t) glGenTextures(1, &t);
    glBindTexture(GL_TEXTURE_2D, t);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    glTexImage2D(GL_TEXTURE_2D, 0, internal, kW, rows, 0, GL_RGBA, type, data);
  }

  void upload() {
    const Data& d = *data_;
    tex(texCenter_, GL_RGBA32F, GL_FLOAT, (int)(d.center.size() / 4 / kW), d.center.data());
    tex(texCov_, GL_RGBA32F, GL_FLOAT, (int)(d.cov.size() / 4 / kW), d.cov.data());
    tex(texSH_, GL_RGBA16F, GL_HALF_FLOAT, (int)(d.sh.size() / 4 / kW), d.sh.data());
    glBindTexture(GL_TEXTURE_2D, 0);
    uploaded_ = true;
  }

  // Every splat in view, far to near, into order_ (visible_ of them): by the depth of
  // its centre where it rests — the beat's moves are small beside the room.
  void sort(const float* rot, float scale, const float* off, float cut, const float* eye, const float* right, const float* up, const float* fwd,
            float focal, float refW, float refH) {
    const Data& d = *data_;
    const int n = d.n;
    depth_.resize((size_t)n);
    ids_.resize((size_t)n);
    // world = rot·(p·scale) + off; its depth = fwd·(world − eye), its side and its
    // height the same with right and up.
    float F[3], Rt[3], U[3];
    for (int k = 0; k < 3; k++) {
      F[k] = scale * (rot[k * 3 + 0] * fwd[0] + rot[k * 3 + 1] * fwd[1] + rot[k * 3 + 2] * fwd[2]);
      Rt[k] = scale * (rot[k * 3 + 0] * right[0] + rot[k * 3 + 1] * right[1] + rot[k * 3 + 2] * right[2]);
      U[k] = scale * (rot[k * 3 + 0] * up[0] + rot[k * 3 + 1] * up[1] + rot[k * 3 + 2] * up[2]);
    }
    const float o[3] = {off[0] - eye[0], off[1] - eye[1], off[2] - eye[2]};
    const float f0 = o[0] * fwd[0] + o[1] * fwd[1] + o[2] * fwd[2];
    const float r0 = o[0] * right[0] + o[1] * right[1] + o[2] * right[2];
    const float u0 = o[0] * up[0] + o[1] * up[1] + o[2] * up[2];
    // a little past the picture's edges: a splat's middle can be out and its body in
    const float tx = refW / 2 / focal * 1.4f + 0.1f, ty = refH / 2 / focal * 1.4f + 0.1f;
    int m = 0;
    float lo = 1e30f, hi = -1e30f;
    for (int k = 0; k < n; k++) {
      const float* c = &d.center[(size_t)k * 4];
      if (c[3] < cut) continue;
      const float z = f0 + F[0] * c[0] + F[1] * c[1] + F[2] * c[2];
      if (z < 0.05f || z > 400.0f) continue;
      const float x = r0 + Rt[0] * c[0] + Rt[1] * c[1] + Rt[2] * c[2];
      const float y = u0 + U[0] * c[0] + U[1] * c[1] + U[2] * c[2];
      if (std::fabs(x) > z * tx + 0.5f || std::fabs(y) > z * ty + 0.5f) continue;
      depth_[(size_t)m] = z;
      ids_[(size_t)m] = (uint32_t)k;
      lo = std::min(lo, z);
      hi = std::max(hi, z);
      m++;
    }
    visible_ = m;
    order_.resize((size_t)std::max(1, m));
    if (m == 0) return;
    // A counting sort on 16 bits of depth, far first.
    counts_.assign(65536, 0);
    keys_.resize((size_t)m);
    const float k = hi > lo ? 65535.0f / (hi - lo) : 0.0f;
    for (int j = 0; j < m; j++) {
      const uint32_t key = 65535u - (uint32_t)((depth_[(size_t)j] - lo) * k);
      keys_[(size_t)j] = (uint16_t)key;
      counts_[key]++;
    }
    uint32_t sum = 0;
    for (auto& c : counts_) { const uint32_t v = c; c = sum; sum += v; }
    for (int j = 0; j < m; j++) order_[counts_[keys_[(size_t)j]]++] = ids_[(size_t)j];
  }

  std::mutex lock_;
  std::vector<std::thread> loaders_;  // one a scan asked for, joined at the close
  std::string path_;
  int generation_ = 0;
  SplatInfo info_;
  std::unique_ptr<Data> pending_, data_;
  bool dropCpu_ = false;

  GLuint prog_ = 0, vao_ = 0, vbo_ = 0, texCenter_ = 0, texCov_ = 0, texSH_ = 0;
  bool uploaded_ = false, failed_ = false;
  std::vector<float> depth_;
  std::vector<uint32_t> ids_, order_, counts_;
  std::vector<uint16_t> keys_;
  int visible_ = 0;
};

}  // namespace ws
