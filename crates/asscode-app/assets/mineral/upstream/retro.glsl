// SPDX-License-Identifier: AGPL-3.0-or-later
// Portable core shared with FabGUI (static/mineralGL/retro.glsl). Keep the two copies identical below this header.
// RetroGL — An Arcade Inside. Pixel grid, palette and CRT pass for the frame
// produced by retro-games.js. Local coordinates are logical pixels, +Y down.
// No samplers here: the host asks retroCell() where to read the frame, reads
// it with nearest filtering, and passes the texel to shadeRetro().

struct RetroSettings {
  vec4 screen; // pixel size in logical px, colour depth (1 or 2 bits), palette 0..3, transparency
  vec4 crt;    // scanlines, phosphor persistence, curvature, refraction
};

struct RetroCell {
  vec2 uv;      // where to read the frame, 0..1, +Y down
  vec2 inside;  // position inside the virtual pixel, 0..1
  vec2 centre;  // centre of the virtual pixel in local logical px
  float shade;  // tube vignette, 0..1
};

struct RetroSurface {
  vec3 screen;
  vec2 bend;
  float opacity;
};

float retroHash(float n) {
  return fract(sin(n * 12.9898 + 4.1414) * 43758.5453);
}

RetroCell retroCell(vec2 local, vec2 size, float seed, RetroSettings s, vec2 frameSize) {
  // Barrel distortion around the surface centre.
  vec2 p = local / size * 2. - 1.;
  float bulge = s.crt.z * .18;
  vec2 q = p * (1. + bulge * dot(p, p)) / (1. + bulge);
  vec2 tube = (q * .5 + .5) * size;
  float pixel = max(1., s.screen.x);
  vec2 grid = tube / pixel;
  vec2 cell = floor(grid);
  // Each surface starts at its own column so neighbours show different parts
  // of the game.
  // The field repeats sideways. Vertically its bottom row sits on the bottom
  // of the surface; a taller surface extends the top row upward.
  float rows = floor(size.y / pixel);
  vec2 texel = vec2(mod(cell.x + floor(retroHash(seed) * frameSize.x), frameSize.x),
    clamp(cell.y + frameSize.y - rows, 0., frameSize.y - 1.));
  float edge = max(abs(q.x), abs(q.y));
  return RetroCell((texel + .5) / frameSize, grid - cell, (cell + .5) * pixel,
    1. - s.crt.z * .55 * smoothstep(.55, 1.05, edge) * smoothstep(.2, 1.4, length(q)));
}

vec3 retroPalette(float palette, float level) {
  // Four tones from darkest to lightest.
  vec3 dark, mid, light, bright;
  if (palette < .5) {         // handheld green
    dark = vec3(.06, .22, .06); mid = vec3(.19, .38, .19); light = vec3(.55, .67, .06); bright = vec3(.61, .74, .06);
  } else if (palette < 1.5) { // amber terminal
    dark = vec3(.10, .04, .01); mid = vec3(.42, .18, .02); light = vec3(.86, .47, .05); bright = vec3(1., .74, .22);
  } else if (palette < 2.5) { // ice
    dark = vec3(.03, .06, .14); mid = vec3(.14, .28, .46); light = vec3(.42, .70, .86); bright = vec3(.86, .96, 1.);
  } else {                    // paper white
    dark = vec3(.05); mid = vec3(.33); light = vec3(.67); bright = vec3(.95);
  }
  if (level < .5) return dark;
  if (level < 1.5) return mid;
  if (level < 2.5) return light;
  return bright;
}

RetroSurface shadeRetro(vec4 texel, RetroCell cell, vec2 local, RetroSettings s) {
  float level = floor(texel.r * 3. + .5);
  // One bit per pixel keeps only the two outer tones.
  if (s.screen.y < 1.5) level = level >= 2. ? 3. : 0.;
  vec3 colour = retroPalette(s.screen.z, level);
  // Phosphor: lit pixels leave a fading trace in the lightest tone.
  float trail = texel.g * s.crt.y;
  colour = max(colour, retroPalette(s.screen.z, 3.) * trail * .7);
  float lit = max(level / 3., trail);
  // Gaps between pixels appear once a pixel is large enough to show them.
  float pixel = max(1., s.screen.x);
  vec2 gap = smoothstep(vec2(0.), vec2(1.2 / pixel), cell.inside) * smoothstep(vec2(0.), vec2(1.2 / pixel), 1. - cell.inside);
  float mask = mix(1., gap.x * gap.y, smoothstep(2.5, 5., pixel) * .45);
  float scan = 1. - s.crt.x * .5 * (.5 + .5 * cos(cell.inside.y * 6.2832));
  colour *= mask * scan * cell.shade;
  // The dark tone is the glass: transparency opens it up first.
  float opacity = 1. - s.screen.w * mix(.96, .30, lit);
  // Refraction reads the desktop once per virtual pixel, a mosaic lens.
  vec2 bend = (cell.centre - local) * s.crt.w;
  return RetroSurface(colour, bend, opacity);
}
