// SPDX-License-Identifier: GPL-3.0-or-later
// Shared gemstone optics. Keep this block in sync with OpalGL and Tahoe.
// Settings: grain size (0.5–1.5), size randomness, iridescence, inclusions.
float gemGrainSize(float seed, vec4 settings) {
  return clamp(settings.x, .5, 1.5) * (1. + .30 * settings.y * (2. * seed - 1.));
}

vec3 gemFleckFlash(float view, float seed, bool ruby) {
  float alignment = 1. - smoothstep(.035, .29, abs(view - (.79 * seed - .39)));
  vec3 low = ruby ? vec3(.31,.012,.028) : vec3(.037,.04,.29);
  vec3 high = ruby ? vec3(.57,.075,.18) : vec3(.036,.21,.44);
  return mix(low, high, smoothstep(-.45, .45, view + .26 * seed)) * alignment;
}

vec3 gemSeed(vec2 cell) {
  vec3 p = fract(mod(cell, 289.).xyx * vec3(.1031,.1030,.0973));
  p += dot(p, p.yxz + 33.33);
  return fract((p.xxy + p.yzz) * p.zyx);
}

vec4 gemInclusionPlane(vec2 point, float pixelWidth, float view, float amount,
                       float depth, vec3 tint) {
  vec2 grid = point / 38.;
  vec3 seed = gemSeed(floor(grid));
  if (seed.x >= amount * mix(.63, .38, depth)) return vec4(0.);
  vec3 shape = gemSeed(floor(grid) + vec2(37., 91.));
  vec2 offset = (fract(grid) - mix(vec2(.21), vec2(.79), seed.yz)) * 38.;
  float size = mix(1.2, 3.05, shape.x) * mix(1., .69, depth);
  float softness = .23 + .42 * depth + .54 * pixelWidth;
  float extent = 1.34 * size + softness;
  if (dot(offset, offset) > extent * extent) return vec4(0.);
  float angle = 6.2831853 * shape.y;
  vec2 axis = vec2(cos(angle), sin(angle));
  vec2 p = vec2(dot(offset, axis), dot(offset, vec2(-axis.y, axis.x))) / size;
  float distanceToChip;
  if (shape.z < .23) {
    distanceToChip = length(p) - .43; // mineral pinpoint
  } else if (shape.z > .89) {
    distanceToChip = max(abs(p.y) - .12 * (1. - .6 * p.x), abs(p.x) - 1.); // needle
  } else {
    distanceToChip = max(max(p.x - .62, -.85 - p.x),
      max(abs(dot(p, vec2(.35,.94)) + .13 * shape.x) - .44,
          abs(dot(p, vec2(.79,-.61))) - .62));
  }
  float coverage = 1. - smoothstep(-softness, softness, distanceToChip * size);
  float plane = depth + .14 * (shape.x - .5);
  float visibility = coverage * (1. - .49 * plane);
  float facing = view + .32 * axis.x - .72 * (shape.x - .5);
  float flash = (1. - smoothstep(.04, .27, abs(facing))) *
    smoothstep(-.24, .26, dot(p, vec2(.63,-.78)));
  return vec4(tint * visibility * (.083 + .47 * flash), .30 * visibility);
}

vec3 gemEmbeddedInclusions(vec3 color, vec2 local, float pixelWidth, float view,
                           float amount, vec3 tint) {
  if (amount <= 0.) return color;
  vec2 parallax = vec2(5. + 9. * view, -3.);
  vec4 near = gemInclusionPlane(local + .21 * parallax, pixelWidth, view, amount, .23, tint);
  vec4 far = gemInclusionPlane(mat2(.94,.34,-.34,.94) * (local + .78 * parallax) +
    vec2(41., 63.), pixelWidth, view, amount, .78, tint.zxy * .67 + tint * .33);
  return (color * (1. - far.a) + far.rgb) * (1. - near.a) + near.rgb;
}
// End shared gemstone optics.
