// SPDX-License-Identifier: AGPL-3.0-or-later
// Portable core shared with FabGUI (static/mineralGL/riptide.glsl). Keep the two copies identical below this header.
// RiptideGL — Living Ocean. All coordinates are logical panel pixels, +Y down.
// The host supplies wave, caustic and current phases and composites the lens.
struct OceanSettings {
  vec4 optics;   // transparency, refraction, depth, clarity
  vec3 finish;   // water color, reflection, roughness
  vec4 waves;    // height, scale, steepness, turbulence
  vec2 wind;     // current bearing in radians, ripples
  vec2 caustic;  // intensity, scale
  vec2 foam;     // density, intensity
  vec4 sky;      // sunlight, moonlight, light bearing in radians, lightning
  vec2 plankton; // density, glow
  float wildlife;
};

struct OceanSurface {
  vec3 water;
  vec2 bend;
  float opacity;
};

float oceanHash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}

float oceanNoise(vec2 p) {
  vec2 cell = floor(p);
  vec2 f = fract(p);
  f *= f * (3. - 2. * f);
  return mix(mix(oceanHash(cell), oceanHash(cell + vec2(1., 0.)), f.x),
    mix(oceanHash(cell + vec2(0., 1.)), oceanHash(cell + 1.), f.x), f.y);
}

mat2 oceanRotation(float angle) {
  float c = cos(angle);
  float s = sin(angle);
  return mat2(c, s, -s, c);
}

// Height and analytical gradient of a sharpened crest. Higher harmonics roll
// into the forward shoulder instead of lifting or displacing panel geometry.
vec3 oceanWave(vec2 p, vec2 direction, float frequency, float advance, float steepness) {
  float phase = dot(p, direction) * frequency - advance;
  float swell = sin(phase);
  float height = swell + steepness * (swell * swell - .5) * .44;
  float slope = cos(phase) * (1. + .88 * steepness * swell);
  return vec3(height, direction * (frequency * slope));
}

float oceanLightWeb(vec2 p, float sharpness) {
  p += .70 * vec2(sin(p.y * .71 + p.x * .37), cos(p.x * .64 - p.y * .29));
  float a = sin(p.x * 1.2 + .86 * sin(p.y * .93));
  float b = sin(dot(p, vec2(-.54, 1.21)) + .79 * cos(p.x * .72));
  float c = sin(dot(p, vec2(.63, .85)) - .68 * sin(p.y * 1.08));
  // Fold overlapping wavefronts into thin, branching curves with softened
  // junctions. A wider and fainter second web reads as a lower light plane.
  float fold = min(abs(a + .57 * b), min(abs(b + .55 * c), abs(c + .52 * a)));
  float line = 1. - smoothstep(.015, sharpness, fold);
  return line * line * (.47 + .53 * smoothstep(.15, 1.6, abs(a) + abs(b)));
}

float oceanWhitecaps(vec2 p, float crest, vec3 waves, float roughness, float motion, vec2 current) {
  float broken = oceanNoise(p * 3.5 - current * .23);
  float lace = oceanNoise(p * 12.7 + waves.yz * .17 - current * .41);
  float foamRise = crest + .46 * broken - .16 * lace;
  float bank = smoothstep(roughness, roughness + .21, foamRise);
  float recede = smoothstep(.25, .76, broken + .11 * sin(motion * .71 + waves.x * 3.));
  float smaller = smoothstep(.39, .69, lace);
  return bank * recede * mix(.27, 1., smaller);
}

float oceanPlankton(vec2 local, float t, float density, float turbulence, float aa, float seed) {
  vec2 cell = floor(local / 27.);
  vec2 id = cell + vec2(seed, 91.);
  float kind = oceanHash(id);
  if (kind >= density * .73) return 0.;
  float phase = oceanHash(id + 27.) * 31.5;
  vec2 origin = vec2(oceanHash(id + 14.), oceanHash(id + 40.));
  origin = mix(vec2(.23), vec2(.77), origin) + .10 * vec2(sin(t * .53 + phase), cos(t * .38 + phase));
  float distance = length((fract(local / 27.) - origin) * 27.);
  float pulse = smoothstep(.38, .95, sin(t * mix(.52, 1.24, kind) + phase) * .5 + .5);
  float core = 1. - smoothstep(.42, 1.6 + aa, distance);
  float halo = 1. - smoothstep(.52, 4.1, distance);
  return pulse * (core + halo * halo * .52) * mix(.57, 1., turbulence);
}

float oceanFish(vec2 p, float aa, float time, float seed) {
  float body = length((p + vec2(-.11, 0.)) / vec2(.66, .27));
  vec2 tail = p + vec2(.62, sin(time * 5.1 + seed) * .095);
  // Forked tail attached to a narrow peduncle; the long axis faces the path.
  float fin = max(abs(tail.y) - .65 * (-tail.x + .15), max(tail.x - .20, -.43 - tail.x + .47 * abs(tail.y)));
  float notch = max(tail.x + .29, abs(tail.y) - .085);
  float shape = min(body - 1., max(fin * 4.1, -notch * 4.1));
  float dorsal = max(abs(p.x + .09) * 1.9 - p.y - .43, p.y + .14);
  return 1. - smoothstep(-aa, aa + .05, min(shape, dorsal * 6.));
}

float oceanWildlife(vec2 local, vec2 size, float time, float density, vec2 ripple, float aa) {
  float result = 0.;
  for (int i = 0; i < 5; ++i) {
    float id = float(i);
    if (id > density * 5.) break;
    // A school loosely shares two orbits. Keep bodies inside a central band.
    float orbit = id < 3. ? time * .18 + .48 : time * .13 + 3.22;
    float s = sin(orbit + id * .18);
    float c = cos(orbit + id * .18);
    float bodyLength = min(size.y * .265, 19.) * (1. - .085 * id);
    vec2 center = size * vec2(.48 + s * .25 + (id - 2.) * .024, .52 + c * .21 + .033 * sin(time * .62 + id * 2.5));
    vec2 p = (local - center + ripple * 1.3) / bodyLength;
    if (abs(p.x) > 1.85 || abs(p.y) > 1.45) continue;
    p = oceanRotation(.31 * s) * p;
    p.x *= (c > 0. ? 1. : -1.) / mix(.30, 1., abs(c));
    float face = smoothstep(.04, .40, abs(c));
    result = max(result, oceanFish(p, aa / bodyLength * 2.1, time, id * 7.1) * face
      * min(1., density * 5. - id) * (1. - .12 * id));
  }
  // An uncommon deeper form, on the same host and clock as the small school.
  float period = time / 360.;
  float visit = fract(period) - mix(.31, .81, oceanHash(vec2(floor(period), 74.)));
  if (density > .6 && visit > 0. && visit < .027) {
    float traverse = visit / .027;
    vec2 p = (local - size * vec2(mix(.87, .18, traverse), .67) + ripple) / min(size.y * .56, 40.);
    p.x = -p.x;
    if (abs(p.x) < 1.3 && abs(p.y) < .6) {
      result = max(result, oceanFish(p, .14, time * .52, 4.) * sin(traverse * 3.14159) * .32);
    }
  }
  return result;
}

OceanSurface shadeRiptide(vec2 local, vec2 size, vec2 edgeNormal, float distance, float aa,
                          float seed, vec3 time, OceanSettings s) {
  float turbulence = s.waves.w;
  float motion = time.x;
  vec2 direction = vec2(cos(s.wind.x), sin(s.wind.x));
  vec2 current = direction * time.z;
  vec2 offset = vec2(oceanHash(vec2(seed, 7.)), oceanHash(vec2(seed, 47.))) * 9.;
  vec2 base = local / s.waves.y + offset;
  vec2 warp = vec2(sin(base.y * .56 + base.x * .43 - motion * .22),
    cos(base.x * .63 - base.y * .69 + motion * .27));
  vec2 p = base + warp * (.086 + .39 * turbulence);

  // Swell, rolling cross-wave, chop, small ripple and wind-driven detail.
  vec3 swell = oceanWave(p, oceanRotation(-.42) * direction, 1.64, motion * .92, s.waves.z);
  vec3 roll = oceanWave(p, oceanRotation(.88) * direction, 3.47, motion * 1.31 + 2.8, s.waves.z);
  vec3 crossWave = oceanWave(p, oceanRotation(-1.26) * direction, 6.2, -motion * 1.78 + .56, s.waves.z * .74);
  vec3 waves = swell * .61 + roll * .26 + crossWave * (.065 + .17 * turbulence);
  if (s.wind.y > 0.) {
    waves += s.wind.y * (.057 * oceanWave(p, oceanRotation(.46) * direction, 11.9, motion * 2.88, .24)
      + (.018 + .021 * turbulence) * oceanWave(p, oceanRotation(-2.6) * direction, 20.3, motion * 3.31, .16));
  }
  float amplitude = s.waves.x;
  float edge = 1. - smoothstep(0., min(11., size.y * .19), -distance);
  vec2 slope = waves.yz * amplitude + edgeNormal * edge * .22;
  vec3 normal = normalize(vec3(-slope, 1.));
  vec3 view = normalize(vec3(-.16, -.37, 1.));
  float facing = max(0., dot(normal, view));
  float fresnel = .022 + .978 * pow(1. - facing, 5.);
  vec3 reflected = reflect(-view, normal);

  // Moving contours below the surface reveal soft banks and deep-water dropoffs.
  // Wavelength-dependent absorption takes amber/red out first, then green.
  vec2 floorDomain = base * .46 - current * .095 + warp * .37 + waves.yz * amplitude * .21;
  float bank = oceanNoise(floorDomain) * .71 + .29 * oceanNoise(floorDomain * 1.78 + 9.1);
  float depth = clamp(.08 + bank * .68 + s.optics.z * .35 + waves.x * amplitude * .11, .04, 1.);
  float deep = smoothstep(.25, .93, depth);
  float clarity = s.optics.w;
  vec3 shallow = mix(vec3(.035, .84, .70), vec3(.112, .35, .76), s.finish.x);
  vec3 abyss = mix(vec3(.008, .213, .335), vec3(.014, .084, .299), s.finish.x);
  vec3 absorption = exp(-vec3(1.32, .61, .28) * depth * (.62 + s.optics.z * .66));
  float daylight = s.sky.x;
  float moonlight = s.sky.y;
  float ambient = .39 + .68 * daylight + .13 * moonlight;
  vec3 water = mix(shallow, abyss, deep * .91) * absorption * ambient;
  water += shallow * (.10 * (1. - deep)) * max(0., -waves.x) * amplitude * ambient;

  if (s.wildlife > 0. && clarity > 0.) {
    float fish = oceanWildlife(local, size, motion, s.wildlife, slope, aa);
    water = mix(water, vec3(.018, .085, .121) * ambient, fish * clarity * (1. - .72 * deep) * .64);
  }
  if (s.caustic.x > 0. && clarity > 0.) {
    vec2 lightFloor = local / s.caustic.y + offset + slope * .77 - current * .085;
    float phase = time.y;
    lightFloor += .53 * vec2(sin(phase * .71 + floorDomain.y), cos(phase * .46 - floorDomain.x));
    float direct = oceanLightWeb(lightFloor, .22 + .13 * deep);
    float diffuse = oceanLightWeb(oceanRotation(.81) * lightFloor * .64 + warp * 1.1 + phase * vec2(.061, -.049), .43);
    float focus = mix(.32, 1., 1. - deep) * (1. - .75 * turbulence) * clarity;
    float caustic = (direct * .71 + diffuse * .29) * focus * s.caustic.x * mix(.27, 1., daylight);
    water += vec3(.24, .83, .85) * caustic * (.36 + .57 * (1. - depth));
  }
  if (s.plankton.x > 0. && s.plankton.y > 0.) {
    float glow = oceanPlankton(local - current * 2.9 + slope, motion, s.plankton.x, turbulence, aa, seed);
    water += vec3(.10, .76, .91) * glow * s.plankton.y * (.19 + .59 * (1. - daylight)) * mix(.34, 1., clarity);
  }

  float skyBand = smoothstep(-.46, .92, reflected.z);
  vec3 daySky = mix(vec3(.48, .80, .91), vec3(.035, .248, .51), skyBand);
  vec3 nightSky = mix(vec3(.105, .225, .36), vec3(.024, .042, .14), skyBand);
  vec3 sky = mix(nightSky, daySky, daylight);
  float smoothness = 1. - s.finish.z;
  float horizon = 1. - smoothstep(.07, .47, abs(reflected.y + .21 + .10 * sin(reflected.x * 3.)));
  sky += mix(vec3(.052, .09, .16), vec3(.19, .27, .25), daylight) * horizon * smoothness;
  float sheen = s.finish.y * (.105 + .23 * smoothness * smoothness + fresnel * .88 + .19 * pow(1. - facing, 2.));
  water = mix(water, sky, min(.84, sheen));

  vec2 bearing = vec2(cos(s.sky.z), sin(s.sky.z));
  vec3 sun = normalize(vec3(bearing * .73, .83));
  vec3 moon = normalize(vec3(-bearing * .42, .85));
  float roughness = s.finish.z;
  float sharpness = mix(150., 17., roughness);
  float sunSpark = pow(max(0., dot(normal, normalize(sun + view))), sharpness);
  float moonSpark = pow(max(0., dot(normal, normalize(moon + view))), sharpness * .72);
  float litShoulder = .81 + .19 * max(0., dot(normal, sun));
  water *= mix(1., litShoulder, daylight);
  water += vec3(1., .94, .74) * sunSpark * daylight * mix(.78, .38, roughness);
  water += vec3(.48, .68, 1.) * moonSpark * moonlight * mix(.68, .34, roughness);

  float caps = 0.;
  if (s.foam.x > 0. && s.foam.y > 0. && amplitude > 0.) {
    float crest = (waves.x * .80 + length(waves.yz) * .17) * amplitude;
    float breakingPoint = 1.20 - .39 * s.foam.x - .28 * s.waves.z - .18 * turbulence;
    caps = oceanWhitecaps(p, crest, waves, breakingPoint, motion, current) * s.foam.y;
    vec3 foam = mix(vec3(.29, .48, .58), vec3(.76, .93, .94), daylight) + vec3(.13, .19, .29) * moonlight;
    water = mix(water, foam, caps * .89);
  }
  if (s.sky.w > 0.) {
    float lightning = s.sky.w * (.16 + .34 * sunSpark + fresnel * .64 + caps * .24);
    water += vec3(.40, .61, .91) * lightning;
  }
  water += edge * (.034 + .07 * max(0., dot(edgeNormal, bearing))) * sky;
  float transmission = s.optics.x * (1. - caps * .65)
    * mix(.53, .96, clarity * (1. - .64 * deep)) * (1. - min(.62, fresnel * s.finish.y));
  vec2 bend = vec2(0.);
  if (s.optics.y > 0.) {
    bend = (normal.xy * mix(7., 16., depth) + warp * turbulence * 1.8 + edgeNormal * edge * 2.1)
      * s.optics.y;
  }
  return OceanSurface(water, bend, 1. - transmission);
}
