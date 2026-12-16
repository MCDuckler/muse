#version 460 core
#include <flutter/runtime_effect.glsl>

// Sun: Lumen's live wallpaper (GNOME's "Dithered Sun" drawn from code) as a scene. Rings
// of colour round a low sun under a chunky ordered dither; the colour by radius is uRamp
// (the stage makes it: wo-render src/sun.rs, from the fitted pictures, between night and
// day, golden in a build). The rings flow outward a wave a bar, breathe on the beat, draw
// in up a build, ripple every eight bars; a drop sends a bright ring out from a flaring
// core. uM1 the day (0 night, 1 day), uM2 how much the music moves it (0.5 as Lumen),
// uM3 the palette's colour in the mid rings, uM4 bigger dither cells. uLook, the hands' own
// (wo-show sunlook.rs): x the light and y the colour, as offsets from 1 (a stage that sends
// none draws as before); z 1 holds the colours as set — no golden or blue hour, no greying,
// no wander of the hue (the ramp leaves them out too) — the music still moves the rings.
// Rust stage only (not in pubspec.yaml).

uniform vec2 uResolution;
// The show's floats, four to a vec4 in the same order (the same setFloat indices,
// the native stage's order too): Metal gives each uniform a buffer slot of its own
// and has 31, so on a Mac every scene past uExposure would not build. The names stay.
uniform vec4 uP0;  // uTime uBeat uBar uPhrase
uniform vec4 uP1;  // uEnergy uIntensity uKick uLow
uniform vec4 uP2;  // uMid uHigh uAir uOnset
uniform vec4 uP3;  // uHue uHue2 uDropNear uBuild
uniform vec4 uP4;  // uHit uVocal uM1 uM2
uniform vec4 uP5;  // uM3 uM4 uHitKick uHitSnare
uniform vec4 uP6;  // uHitTop uBeatDecay uBarDecay uBarSaw
uniform vec4 uP7;  // uPhraseSaw uDownbeat uExposure uBandLow
uniform float uBandMid;
uniform float uBandHigh;
uniform float uBarIndex;
#define uTime uP0.x
#define uBeat uP0.y
#define uBar uP0.z
#define uPhrase uP0.w
#define uEnergy uP1.x
#define uIntensity uP1.y
#define uKick uP1.z
#define uLow uP1.w
#define uMid uP2.x
#define uHigh uP2.y
#define uAir uP2.z
#define uOnset uP2.w
#define uHue uP3.x
#define uHue2 uP3.y
#define uDropNear uP3.z
#define uBuild uP3.w
#define uHit uP4.x
#define uVocal uP4.y
#define uM1 uP4.z
#define uM2 uP4.w
#define uM3 uP5.x
#define uM4 uP5.y
#define uHitKick uP5.z
#define uHitSnare uP5.w
#define uHitTop uP6.x
#define uBeatDecay uP6.y
#define uBarDecay uP6.z
#define uBarSaw uP6.w
#define uPhraseSaw uP7.x
#define uDownbeat uP7.y
#define uExposure uP7.z
#define uBandLow uP7.w
uniform vec4 uLook;
uniform sampler2D uRamp;

out vec4 fragColor;

// 4x4 Bayer, 0..15/16 (the picture's is transposed: call with (y, x))
float b2(vec2 a) {
  a = mod(a, 2.0);
  return fract(a.x * 0.5 + a.y * a.y * 0.75);
}
float b4(vec2 a) {
  return b2(a) + b2(floor(a * 0.5)) * 0.25;
}

vec3 hsl(float h, float s, float l) {
  vec3 p = abs(fract(vec3(h) + vec3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
  vec3 rgb = mix(vec3(1.0), clamp(p - 1.0, 0.0, 1.0), s);
  return l + (rgb - 0.5) * (1.0 - abs(2.0 * l - 1.0));
}

void main() {
  vec2 px = FlutterFragCoord().xy;
  float k = clamp(uM2 * 2.0, 0.0, 2.0);  // the music's share, 1 as Lumen's default
  float s = min(k, 1.0);
  float day = clamp(uM1, 0.0, 1.0);
  bool held = uLook.z > 0.5;

  // cover: the picture's 4096 square centred on the stage
  float scale = max(uResolution.x, uResolution.y) / 4096.0;
  vec2 img = (px - 0.5 * uResolution) / scale + 2048.0;
  float cellPx = 8.0 * (1.0 + floor(clamp(uM4, 0.0, 1.0) * 3.0 + 0.5));
  vec2 cell = floor(img / cellPx);
  vec2 cc = (cell + 0.5) * cellPx;

  // a build is golden hour: the sun sinks toward the horizon (sun.rs Daylight::of_show)
  float golden = held ? 0.0 : clamp(s * uBuild, 0.0, 1.0);
  vec2 sun = vec2(2048.0, 2938.0 + 240.0 * golden);
  float r0 = length(cc - sun);

  // the beat: a swell then a fall, beat one harder, more with the energy
  float breath = k * 0.025 * (uBeatDecay * (0.5 + uEnergy) + 0.6 * uDownbeat) + k * 0.01 * uHitKick;
  // up a build the rings draw in toward the core
  float tighten = k * 0.1 * uBuild;
  float r = r0 / (1.0 + breath) * (1.0 + tighten);
  // a ripple out through the rings at the start of every eight bars
  if (mod(floor(uBarIndex + 0.5), 8.0) < 0.5) {
    float d = (r0 - uBarSaw * 3600.0) / 220.0;
    r -= k * 1.8 * (1.0 - uBarSaw) * 90.0 * d * exp(-d * d);
  }
  // the rings flow outward, a wave a bar, calm at the core
  float flow = 26.0 + 35.0 * k * (0.4 + uEnergy);
  r += flow * sin(r0 * 0.00698 - 6.2831853 * uBarSaw) * smoothstep(120.0, 700.0, r0);

  vec4 ramp = texture(uRamp, vec2(clamp(r / 4096.0, 0.0, 1.0), 0.5));
  vec3 c = ramp.rgb;

  // the drop: near it (uDropNear 1 as it lands) and past the build, a bright ring out
  float shock = 0.0, shockR = 0.0, flare = 0.0, kick = 0.0;
  if (uDropNear > 0.0 && uBuild < 0.05) {
    float sd = (1.0 - uDropNear) * 32.0;  // beats from the drop
    shockR = sd / 12.0 * 3800.0;
    shock = k * 0.35 * max(0.0, 1.0 - sd / 12.0);
    flare = k * 0.25 * exp(-sd / 4.0);
    kick = 0.35 * exp(-sd / 6.0);
  }

  // the colours wander: a turn of hue (YIQ), the white core left alone
  float turn = held ? 0.0 : 0.22 * sin(uTime * 6.2831853 / 300.0) + kick;
  {
    float y = dot(c, vec3(0.299, 0.587, 0.114));
    float i = dot(c, vec3(0.596, -0.274, -0.322));
    float q = dot(c, vec3(0.211, -0.523, 0.312));
    float cs = cos(turn), sn = sin(turn);
    float i2 = i * cs - q * sn;
    float q2 = i * sn + q * cs;
    c = clamp(vec3(y + 0.956 * i2 + 0.621 * q2, y - 0.272 * i2 - 0.647 * q2, y - 1.106 * i2 + 1.703 * q2), 0.0, 1.0);
  }
  // the palette's colour in the mid rings
  vec3 w = vec3(0.2126, 0.7152, 0.0722);
  vec3 tint = hsl(uHue, 0.75, 0.55);
  float lum = dot(c, w);
  vec3 tinted = tint * (lum / max(dot(tint, w), 0.05));
  c = mix(c, clamp(tinted, 0.0, 1.0), clamp(uM3, 0.0, 1.0) * s * ramp.a);
  // a quiet stretch greys a little, a build brings the colour up
  float sat = held ? 1.0 : 1.0 - 0.08 * s * clamp(1.0 - uIntensity, 0.0, 1.0) + 0.15 * s * uBuild;
  // the hands' colour and light
  sat *= max(1.0 + uLook.y, 0.0);
  lum = dot(c, w);
  c = max(mix(vec3(lum), c, sat), 0.0) * max(1.0 + uLook.x, 0.0);
  c += flare * exp(-r0 / 420.0) * vec3(1.0, 0.92, 0.82);
  float sh = (r0 - shockR) / 140.0;
  c += shock * exp(-sh * sh) * vec3(1.0, 0.93, 0.97);

  // the dither: the pictures' steps per channel, night to day
  vec3 steps = mix(vec3(16.0, 14.0, 14.0), vec3(32.0, 23.0, 27.0), day);
  c = clamp(c, 0.0, 1.0) * 255.0;
  float t = b4(vec2(cell.y, cell.x)) + 1.0 / 32.0;
  vec3 qc = floor(c / steps + t) * steps;
  fragColor = vec4(clamp(qc / 255.0, 0.0, 1.0), 1.0);
}
