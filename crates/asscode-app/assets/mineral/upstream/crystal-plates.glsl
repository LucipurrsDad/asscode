// SPDX-License-Identifier: GPL-3.0-or-later
// Shared by MineralGL and the geological stones. Distances are in cell space.
struct GeoCell {
  float f1;     // distance to the nearest site
  float f2;     // distance to the second nearest site
  vec2 id;      // lattice cell of the nearest site
  vec2 offset;  // from the point to the nearest site
};

// Cellular noise on a jittered lattice: grains, crystals, bubbles, clasts.
GeoCell geoCells(vec2 p, float jitter) {
  vec2 cell = floor(p);
  GeoCell result = GeoCell(8., 8., vec2(0.), vec2(0.));
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 id = cell + vec2(float(i), float(j));
      vec2 site = id + .5 + jitter * (vec2(mineralHash(id + 1.7), mineralHash(id + 9.3)) - .5);
      vec2 offset = site - p;
      float distance = length(offset);
      if (distance < result.f1) {
        result.f2 = result.f1;
        result.f1 = distance;
        result.id = id;
        result.offset = offset;
      } else if (distance < result.f2) {
        result.f2 = distance;
      }
    }
  }
  return result;
}

// Labradorite: the graphite matrix and cleavage planes stay put. Only the
// light returned by each stack of feldspar lamellae changes with the view.
vec3 labradoriteFlash(vec2 local, float pixelWidth, float seed, float view,
                      out vec3 body, out float fill) {
  vec2 p = mat2(.857, .515, -.515, .857) * local + vec2(107., 127.) * seed;
  float cloud = mineralFbm(p / 92. + 4.6);
  float chips = mineralFbm(p / 17. + 31.7);
  float grain = mineralFineGrain(p, 2.7, pixelWidth);
  vec2 drift = vec2(mineralGrain(p / 59. + 51.), cloud) - .5;
  vec2 fault = p + drift * vec2(40., 21.) + vec2(3., 6.) * (chips - .5);
  GeoCell plate = geoCells(fault / vec2(193., 97.), .95);
  float tilt = mineralHash(plate.id + 7.3);
  float habit = mineralHash(plate.id + 32.4);
  float tint = mineralHash(plate.id + 19.1);

  // Parallel twins in one crystal, interrupted at the next fracture. Fine
  // striae follow the same axis; taper them out below the pixel footprint.
  float rotation = .45 * (habit - .36) - 1.34 * step(.72, habit);
  vec2 axis = vec2(cos(rotation), sin(rotation));
  vec2 uv = mat2(axis.x, axis.y, -axis.y, axis.x) * p;
  uv.y += 2.1 * (cloud - .5) + .65 * (chips - .5);
  float pitch = 7. + 15. * tint;
  float bundle = uv.y / pitch + 8. * habit;
  float aa = max(.32, .72 * pixelWidth);
  vec2 group = plate.id + vec2(floor(bundle + .5), .71);
  float twin = mix(mineralHash(group - vec2(1.,0.)), mineralHash(group),
    smoothstep(-aa, aa, pitch * (fract(bundle + .5) - .5)));
  float fibres = mineralGrain(uv / vec2(36., 1.6) + 6.1);
  float streak = (fibres - .5) * smoothstep(1., 1.7, 1.6 / pixelWidth);
  float zoning = mineralGrain(uv / vec2(74., 16.) + 7.5);
  float band = .57 * zoning + .22 * twin + .21 * chips;

  // A chipped dark core with a glint on the surviving lip. A second set
  // of hairline splits cuts across the twins, not through the whole slab.
  float seam = (plate.f2 - plate.f1) * 50.;
  float ragged = (chips - .5) * 2.4 + grain;
  float joint = seam - max(0., ragged + .42);
  float crack = 1. - smoothstep(-aa, aa, joint);
  float lip = (1. - smoothstep(.15, .85 + aa, abs(joint - 1.1))) * smoothstep(.36, .68, chips);
  float plane = (p.x + .24 * p.y + 12. * cloud + ragged) / 65.;
  float shift = mineralHash(vec2(floor(plane), 14.3));
  float split = (fract(plane) - .16 - .68 * shift) * 65.;
  float lengthMask = smoothstep(.34, .62, cloud + .19 * ragged + .28 * (shift - .5));
  float fissure = (1. - smoothstep(.11, .53 + aa, abs(split))) * lengthMask;
  float pits = smoothstep(.69, .83, chips + .25 * grain + .18 * streak);
  float broken = max(crack, max(fissure, pits));

  // Patches of smoky matrix interrupt the planes, with fine shreds of
  // unaltered feldspar left in the transition zone.
  float density = mineralFbm((uv + drift * 33.) / vec2(68., 34.) + 29.);
  float field = .61 * density + .39 * cloud + .24 * (chips - .5) + .085 * (streak + grain);
  float clear = smoothstep(.37, .42, field);
  float slate = clamp(.49 * cloud + .27 * density + .24 * band + .29 * grain + .22 * streak, 0., 1.);
  body = mix(vec3(.027,.038,.060), vec3(.33,.34,.35), slate * slate);
  float veil = smoothstep(.6, .77, chips + .1 * grain) * (1. - clear * .8);
  body += vec3(.11,.12,.12) * veil;
  body *= 1. - .72 * broken;
  fill = mix(.88, .99, broken);

  // The interference peak travels across a plate; neighbouring twins have
  // different normals. The same boundary clips both the core and its halo.
  float angle = .63 * view - 1.49 * (tilt - .5) + .37 * (twin - .5)
    + dot(plate.offset, vec2(.43,-.24)) + .16 * (zoning - .5);
  float flash = 1. - smoothstep(.01, .48, abs(angle));
  float halo = 1. - smoothstep(.14, .66, abs(angle));
  float strength = (.85 * flash + .15 * halo) * (.07 + .93 * clear)
    * max(0., .64 + .96 * (band - .42) + .47 * streak + .33 * grain);
  float hue = .32 * tint + .42 * zoning + .26 * density + .58 * angle + .14 * streak;
  vec3 blue = mix(vec3(.030,.060,.59), vec3(.014,.27,1.18), smoothstep(.21, .48, hue));
  blue = mix(blue, vec3(.042,.56,.74), smoothstep(.45, .76, hue));
  float gold = smoothstep(.77, .86, .34 * tint + .41 * twin + .25 * density + .16 * streak + .21 * angle);
  vec3 fire = mix(blue, vec3(.76,.36,.060), gold);
  float fleck = smoothstep(.70, .92, chips + .73 * grain + .36 * streak);
  float glint = lip * (.13 + flash) + .41 * fleck
    + .21 * (1. - smoothstep(0., .84 + aa, abs(split - 1.))) * lengthMask;
  return (fire * strength + vec3(.21,.26,.29) * glint) * (1. - broken);
}
