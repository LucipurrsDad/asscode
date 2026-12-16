// SPDX-License-Identifier: GPL-3.0-only
// Adapted from LucipurrsDad/MineralGL, shaders/mineral.glsl (b4172b6).
// The host supplies lgOpticalBackdropLinear and the compositor's SDF.
// Positions, pane dimensions and radius are in logical pixels, y down.
const int JADE = 0;
const int PATINA = 1;
const int SAPPHIRE = 2;
const int AMBER = 3;
const int LABRADORITE = 4;
const int OBSIDIAN = 5;
const int FLUORITE = 6;
const int AGATE = 7;
const int RUBY = 8;

struct MineralOptics {
  vec3 body;        // Substrate color in display space.
  vec3 absorption;  // Wavelength-dependent extinction.
  vec3 sheen;       // Reflecting interface in approximate linear light.
  float ior;
  float fill;
  float scatter;
};

MineralOptics mineralOptics(int profile) {
  switch (profile) {
    case JADE: return MineralOptics(vec3(.75,.90,.79), vec3(.57,.28,.49),
      vec3(.75,1.,.87), 1.54,.79,.47);
    case PATINA: return MineralOptics(vec3(.31,.23,.18), vec3(.58,1.27,1.64),
      vec3(1.,.48,.24), 1.53,.68,.24);
    case SAPPHIRE: return MineralOptics(vec3(.07,.15,.35), vec3(2.45,1.55,.39),
      vec3(.43,.68,1.), 1.76,.55,.04);
    case RUBY: return MineralOptics(vec3(.32,.034,.085), vec3(.37,2.55,1.97),
      vec3(1.,.47,.60), 1.76,.55,.04);
    case AMBER: return MineralOptics(vec3(.55,.30,.10), vec3(.24,.86,2.53),
      vec3(1.,.79,.45), 1.54,.54,.095);
    case LABRADORITE: return MineralOptics(vec3(.10,.17,.19), vec3(1.49,1.19,.92),
      vec3(.48,.92,1.), 1.56,.68,.16);
    case FLUORITE: return MineralOptics(vec3(.77,.86,.87), vec3(.56,.35,.48),
      vec3(.88,.79,1.), 1.43,.66,.10);
    case AGATE: return MineralOptics(vec3(.85,.73,.62), vec3(.35,.69,.95),
      vec3(1.,.79,.64), 1.54,.76,.33);
    default: return MineralOptics(vec3(.065,.073,.087), vec3(2.02,1.86,1.65),
      vec3(.84,.90,1.), 1.49,.54,0.); // Obsidian
  }
}

float mineralHash(vec2 cell) {
  vec3 p = fract(vec3(cell.xyx) * .1031);
  p += dot(p, p.yzx + 33.33);
  return fract((p.x + p.y) * p.z);
}

float mineralGrain(vec2 p) {
  vec2 cell = floor(p);
  vec2 f = fract(p);
  vec2 w = f * f * (3. - 2. * f);
  return mix(mix(mineralHash(cell), mineralHash(cell + vec2(1.,0.)), w.x),
    mix(mineralHash(cell + vec2(0.,1.)), mineralHash(cell + 1.), w.x), w.y);
}

struct AmberInclusion {
  vec3 transmission;
  vec3 scatter;
  vec2 bend;
};

float amberStroke(vec2 p, vec2 start, vec2 end, float root, float tip) {
  vec2 axis = end - start;
  float t = clamp(dot(p - start, axis) / dot(axis, axis), 0., 1.);
  return length(p - start - t * axis) - mix(root, tip, t);
}

float amberOval(vec2 p, vec2 radii) {
  return (length(p / radii) - 1.) * min(radii.x, radii.y);
}

float amberCoverage(float distance, float softness) {
  return 1. - smoothstep(-softness, softness, distance);
}

float amberTwig(vec2 p, float shape) {
  vec2 kink = vec2(-.25, .22 * (shape - .5));
  vec2 joint = vec2(.27, -.18 + .18 * shape);
  float branch = min(amberStroke(p, vec2(-.94,-.12), kink, .12, .09),
    min(amberStroke(p, kink, joint, .09, .065),
      amberStroke(p, joint, vec2(.94,.17), .065, .018)));
  if (shape > .37) {
    vec2 fork = vec2(.32,.39 + .16 * shape);
    branch = min(branch, min(amberStroke(p, kink, fork, .064, .044),
      amberStroke(p, fork, vec2(.59,.67), .044, .012)));
  }
  return branch;
}

float amberInsect(vec2 p, float shape) {
  float body = min(amberOval(p - vec2(.33,0.), vec2(.42,.23)),
    min(amberOval(p + vec2(.15,0.), vec2(.15,.19)),
        amberOval(p + vec2(.42,0.), vec2(.125,.137))));
  // Mirror the three articulated legs and one antenna. The slight skew
  // gives the two sides different silhouettes without changing their count.
  vec2 side = vec2(p.x + .23 * (shape - .5) * p.y, abs(p.y));
  float front = min(amberStroke(side, vec2(-.24,.075), vec2(-.49,.30), .043, .031),
                    amberStroke(side, vec2(-.49,.30), vec2(-.68,.53), .031, .013));
  float middle = min(amberStroke(side, vec2(-.11,.133), vec2(-.15,.40), .043, .032),
                     amberStroke(side, vec2(-.15,.40), vec2(.02,.66), .032, .015));
  float hind = min(amberStroke(side, vec2(.05,.14), vec2(.24,.40), .048, .035),
                   amberStroke(side, vec2(.24,.40), vec2(.56,.60), .035, .017));
  float antenna = min(amberStroke(side, vec2(-.48,.087), vec2(-.69,.21), .027, .021),
                      amberStroke(side, vec2(-.69,.21), vec2(-.95,.37), .021, .009));
  return min(body, min(min(front, middle), min(hind, antenna)));
}

float amberFragment(vec2 p, float shape) {
  // An intersection of asymmetric half planes gives a chipped convex polygon.
  float sides = max(p.x - .56, -.78 - p.x);
  float crowns = max(dot(p, vec2(-.36,.93)) - (.39 + .18 * shape),
                     dot(p, vec2(.22,-.97)) - .43);
  float cuts = max(dot(p, vec2(.71,.70)) - .46, dot(p, vec2(-.71,-.70)) - .52);
  return max(sides, max(crowns, cuts));
}

float amberLeaf(vec2 p, float shape) {
  p.y += .13 * p.x * p.x;
  float width = (.33 + .14 * shape) * (1. - p.x * p.x);
  // Uneven margins and a broken tip on one side.
  width *= .94 + .09 * sin(p.x * 23. + shape * 5.);
  return max(abs(p.y) - width, max(p.x - .83, -.90 - p.x + .36 * p.y));
}

AmberInclusion amberLayer(vec2 local, float pixelWidth, float viewAngle, vec3 settings,
                           bool deep) {
  AmberInclusion result = AmberInclusion(vec3(1.), vec3(0.), vec2(0.));
  float pitch = deep ? 88. : 104.;
  float layer = deep ? .78 : .23;
  // Parallax is tied to coordinates and view angle, never to backdrop motion.
  vec2 projected = local + vec2(8. + 15. * viewAngle, -7.) * layer * settings.z;
  if (deep) projected = mat2(.94,.34,-.34,.94) * projected + vec2(41.,63.);
  vec2 grid = projected / pitch;
  vec2 cell = floor(grid) + (deep ? vec2(21.,17.) : vec2(5.,11.));
  if (mineralHash(cell) >= min(.90, settings.x * (deep ? .35 : .43))) return result;

  float kind = mineralHash(cell + vec2(31.,7.));
  float shape = mineralHash(cell + vec2(14.,53.));
  float scaleSeed = mineralHash(cell + vec2(67.,8.));
  float baseSize = kind >= .957 ? mix(17., 22., scaleSeed) : mix(5.5, 12.5, scaleSeed);
  baseSize *= deep ? .78 : 1.;
  float size = baseSize * settings.y;
  float plane = .12 + settings.z * (layer + .13 * (scaleSeed - .5));
  float softness = (.32 + .90 * plane + .53 * pixelWidth) / size;
  // Reserve room for the maximum size so the jittered centers stay put as
  // inclusion size, anti-aliasing, or display scaling changes.
  float margin = (1.13 * baseSize * 1.55 + 4.) / pitch;
  vec2 jitter = vec2(mineralHash(cell + vec2(8.,24.)), mineralHash(cell + vec2(16.,4.)));
  vec2 origin = mix(vec2(margin), vec2(1. - margin), jitter);
  vec2 delta = (fract(grid) - origin) * (pitch / size);
  // Each inclusion fits within its own cell at the supported size range.
  // Reject surrounding pixels before the expensive shape work.
  float extent = 1.13 + 2. * softness;
  if (dot(delta, delta) > extent * extent) return result;
  float angle = 6.2831853 * mineralHash(cell + vec2(39.,16.));
  float c = cos(angle);
  float s = sin(angle);
  mat2 rotation = mat2(c,-s,s,c);
  vec2 p = rotation * delta;
  float visibility = exp(-1.37 * plane);
  vec3 tint = mix(vec3(.35,.24,.14), vec3(.58,.41,.22), plane);
  float mask;

  if (kind < .28) {
    vec2 axes = vec2(.58 + .29 * shape, .91 - .25 * shape);
    vec2 normal = p / axes;
    float r = length(normal);
    float edge = 1. - smoothstep(.025, .19 + softness, abs(r - 1.));
    float facing = dot(normal, normalize(rotation * vec2(-.54,-.84)));
    float glow = smoothstep(-.05, .9, facing);
    result.transmission -= visibility * edge * (1. - glow) * vec3(.31,.37,.39);
    result.scatter = visibility * edge * glow * vec3(.59,.35,.14);
    // Refract the same backdrop sampled by the surrounding resin.
    float lens = 1. - smoothstep(.72, 1. + softness, r);
    result.bend = -delta * size * .30 * lens * visibility;
    if (deep) result.bend = transpose(mat2(.94,.34,-.34,.94)) * result.bend;
    return result;
  }

  if (kind < .64) {
    if (shape > .68) {
      float fiber = min(amberStroke(p, vec2(-.90,.15), vec2(-.06,-.28), .06, .046),
                        amberStroke(p, vec2(-.06,-.28), vec2(.80,-.01), .046, .012));
      fiber = min(fiber, amberStroke(p, vec2(-.49,.40), vec2(.58,.14), .04, .012));
      mask = .68 * amberCoverage(fiber, softness);
    } else {
      mask = .79 * amberCoverage(amberLeaf(p, shape), softness);
      float vein = amberStroke(p, vec2(-.88,.0), vec2(.66,-.05), .047, .012);
      result.scatter = visibility * mask * amberCoverage(vein, softness) * vec3(.17,.092,.031);
    }
    tint = mix(vec3(.34,.33,.14), vec3(.61,.44,.22), shape);
  } else if (kind < .795) {
    mask = amberCoverage(amberTwig(p, shape), softness);
  } else if (kind < .957) {
    mask = amberCoverage(amberFragment(p, shape), softness) * mix(.50, .96, shape);
    float facet = smoothstep(-.16, .045, dot(p, vec2(.67,-.74)));
    tint = mix(vec3(.43,.58,.51), vec3(.67,.31,.14), shape);
    result.scatter = mask * visibility * facet * mix(vec3(.04,.079,.064), vec3(.27,.13,.037), shape);
  } else {
    mask = amberCoverage(amberInsect(p, shape), softness);
    tint = vec3(.19,.11,.063);
    if (shape > .40) {
      vec2 wing = vec2(p.x, abs(p.y)) - vec2(.19,.31);
      wing.y -= .49 * wing.x;
      float membrane = amberCoverage(amberOval(wing, vec2(.50,.21)), softness) * (1. - mask);
      result.scatter = membrane * visibility * vec3(.11,.081,.043);
      result.transmission -= membrane * visibility * vec3(.12,.16,.16);
    }
  }
  result.transmission *= mix(vec3(1.), tint, mask * visibility);
  return result;
}

// --- JadeGL and PatinaGL detail -------------------------------------------
// Keep this block in sync with FabGUI (static/mineralGL/mineral.glsl).
// Five vectors of settings, all in 0..1 unless noted. Hosts that do not pass
// them get mineralDetailDefaults().
//   JadeGL    a: green hue, milk tone, inclusion tone, white coverage
//             b: inclusion density, inclusion size, inclusion complexity, boundary sharpness
//             c: vein intensity, internal depth, translucency, light scattering
//             d: material opacity, refraction (0..2), frost in px (0..12), unused
//             e: green saturation (0..2), surface polish, unused, unused
//   PatinaGL  a: patina coverage, copper hue, patina hue, pale deposits
//             b: grain intensity, grain scale in px (1..8), pattern size in px (40..260), boundary sharpness
//             c: boundary complexity, surface relief, copper reflectivity, patina roughness
//             d: material opacity, refraction (0..2), frost in px (0..12), unused
//             e: unused
struct MineralDetail {
  vec4 a;
  vec4 b;
  vec4 c;
  vec4 d;
  vec4 e;
};

struct MineralBody {
  vec3 body;     // display-space substrate colour
  vec3 sheen;    // reflecting interface
  float fill;    // how much of the pixel is substrate rather than backdrop
  float scatter; // diffusion of the transmitted backdrop
  float light;   // relief shading multiplier around 1
  float gloss;   // extra specular, added in linear light
};

MineralDetail mineralDetailDefaults(int profile) {
  if (profile == PATINA) {
    return MineralDetail(vec4(.58, .5, .5, .45), vec4(.55, 2.6, 120., .72),
      vec4(.7, .55, .6, .7), vec4(.9, 1., 0., 0.), vec4(0.));
  }
  return MineralDetail(vec4(.5, .5, .5, .42), vec4(.5, .5, .6, .62),
    vec4(.5, .6, .55, .5), vec4(.88, 1., 0., 0.), vec4(1., .6, 0., 0.));
}

// Four octaves of value noise, each rotated so the lattice never lines up.
float mineralFbm(vec2 p) {
  float sum = 0., weight = .5;
  for (int octave = 0; octave < 4; octave++) {
    sum += weight * mineralGrain(p);
    p = mat2(1.6, 1.2, -1.2, 1.6) * p + vec2(17.3, 5.1);
    weight *= .5;
  }
  return sum / .9375;
}

// Thin bright ridges where a noise field crosses its midpoint: veins, cracks.
float mineralRidge(vec2 p) {
  return 1. - abs(2. * mineralFbm(p) - 1.);
}

// Scattered round particles: one candidate per cell, with a random radius.
float mineralSpecks(vec2 p, float amount, float softness) {
  vec2 cell = floor(p);
  vec2 f = fract(p);
  float present = step(1. - amount, mineralHash(cell + 3.7));
  vec2 centre = .25 + .5 * vec2(mineralHash(cell + 11.3), mineralHash(cell + 29.1));
  float radius = .10 + .22 * mineralHash(cell + 41.9);
  return present * (1. - smoothstep(radius - softness, radius + softness, length(f - centre)));
}

// High-frequency grain that fades out before it can alias: two octaves at a
// chosen pixel size, attenuated as that size approaches the pixel footprint.
float mineralFineGrain(vec2 local, float size, float pixelWidth) {
  float visible = smoothstep(1.2, 2.6, size / max(pixelWidth, .0001));
  float grain = .62 * mineralGrain(local / size + 91.7) + .38 * mineralGrain(local / (size * .47) + 13.1);
  return (grain - .5) * visible;
}

MineralBody patinaBody(vec2 local, float pixelWidth, float seed, MineralDetail s) {
  float coverage = clamp(s.a.x, 0., 1.);
  float sharp = clamp(s.b.w, 0., 1.);
  float complexity = clamp(s.c.x, 0., 1.);
  vec2 p = local / clamp(s.b.z, 40., 260.) + vec2(seed * 1.37, seed * .71);

  // Oxidation field: warped fbm for the big interconnected regions, ridges
  // for branching fingers, a finer octave for eroded edges.
  vec2 warp = vec2(mineralFbm(p * 1.3 + 4.1), mineralFbm(p * 1.3 + vec2(31.7, 12.9))) - .5;
  vec2 q = p + warp * (.35 + 1.1 * complexity);
  float broad = mineralFbm(q);
  float branches = mineralRidge(q * 2.3 + 7.7);
  float erosion = mineralFbm(q * 6.1 + 2.9);
  float field = broad + complexity * (.20 * (branches - .62) + .16 * (erosion - .5));
  float threshold = mix(.84, .22, coverage);
  float width = mix(.20, .012, sharp);
  float oxide = smoothstep(threshold - width, threshold + width, field);
  // Small isolated deposits on bare metal and small islands of copper in the patina.
  // Irregular blots rather than discs: a fine noise field cut near its peaks,
  // more common close to the main boundary than far from it.
  float near = 1. - smoothstep(0., .30, abs(field - threshold));
  float blots = mineralFbm(q * 9.5 + 5.);
  float cut = mix(.80, .66, complexity) - .10 * near;
  float island = smoothstep(cut, cut + .02 + .10 * (1. - sharp), blots);
  oxide = max(oxide, island * coverage);
  float pits = mineralFbm(q * 8.3 + 37.);
  float bare = smoothstep(cut + .03, cut + .05 + .10 * (1. - sharp), pits);
  oxide *= 1. - bare * (1. - .55 * coverage);
  float thickness = smoothstep(threshold, threshold + .30, field) * oxide;
  float edgeBand = 4. * oxide * (1. - oxide);

  // Exposed copper: reddish-brown to bright salmon, brushed scratches, and a
  // dark tarnish halo where oxidation is starting.
  float tone = mineralFbm(p * 3.7 + 19.);
  float hue = clamp(s.a.y, 0., 1.);
  vec3 copperDark = mix(vec3(.36, .13, .075), vec3(.34, .19, .09), hue);
  vec3 copperBright = mix(vec3(.80, .36, .23), vec3(.84, .50, .22), hue);
  vec3 copper = mix(copperDark, copperBright, smoothstep(.2, .85, tone));
  float scratch = mineralGrain(vec2(dot(local, vec2(.94, .34)) / 1.7, dot(local, vec2(-.34, .94)) / 46.) + seed);
  float scratches = smoothstep(.86, .97, scratch) * smoothstep(1.2, 2.4, 1.7 / max(pixelWidth, .0001))
    * smoothstep(.35, .7, mineralGrain(p * 5.1 + 61.));
  copper = mix(copper, copperBright * 1.08, scratches * .28);
  float tarnish = smoothstep(threshold - .22, threshold, field) * (1. - oxide);
  copper = mix(copper, vec3(.16, .085, .06), tarnish * .62);

  // Verdigris: teal body, turquoise where it is thick, pale chalky deposits,
  // dark crevices, and mineral grain.
  float patinaHue = clamp(s.a.z, 0., 1.);
  vec3 teal = mix(vec3(.12, .46, .34), vec3(.09, .42, .50), patinaHue);
  vec3 turquoise = mix(vec3(.42, .86, .64), vec3(.34, .84, .86), patinaHue);
  float mottle = mineralFbm(q * 4.3 + 53.);
  vec3 verdigris = mix(teal, turquoise, smoothstep(.25, .8, .55 * mottle + .45 * thickness));
  float pale = smoothstep(.50, .70, mineralFbm(q * 7.9 + 71.)) * clamp(s.a.w, 0., 1.);
  verdigris = mix(verdigris, vec3(.86, .97, .90), pale * (.45 + .5 * thickness));
  float crevice = smoothstep(.55, .9, mineralRidge(q * 5.3 + 23.)) * thickness;
  verdigris *= 1. - .42 * crevice;
  float grain = mineralFineGrain(local, clamp(s.b.y, 1., 8.), pixelWidth);
  verdigris *= 1. + 1.25 * clamp(s.b.x, 0., 1.) * grain;
  copper *= 1. + .28 * clamp(s.b.x, 0., 1.) * grain;

  vec3 body = mix(copper, verdigris, oxide);
  body *= 1. - .30 * edgeBand * (1. - thickness);

  // Relief: the deposit stands proud of the metal. Light it from the top left
  // using the slope of the oxidation height.
  float height = oxide * (.6 + .4 * thickness) + .18 * grain * oxide;
  vec2 slope = vec2(dFdx(height), dFdy(height)) / max(pixelWidth, .0001);
  float light = 1. + clamp(s.c.y, 0., 1.) * clamp(dot(slope, vec2(.54, .84)) * 2.6, -.45, .55);

  float reflect = clamp(s.c.z, 0., 1.);
  float rough = clamp(s.c.w, 0., 1.);
  vec3 sheen = mix(vec3(1., .52, .30) * (.35 + 1.1 * reflect), vec3(.45, .82, .70) * (1. - .85 * rough), oxide);
  // A soft metallic glow on bare copper, broken up by the scratches.
  float gloss = (1. - oxide) * reflect * (.030 + .075 * scratches + .04 * smoothstep(.55, .9, tone));
  return MineralBody(body, sheen, mix(.90, .84, oxide), mix(.10, .30, oxide), light, gloss);
}

MineralBody jadeBody(vec2 local, float pixelWidth, float seed, vec2 parallax, MineralDetail s) {
  float sharp = clamp(s.b.w, 0., 1.);
  float complexity = clamp(s.b.z, 0., 1.);
  float depth = clamp(s.c.y, 0., 1.);
  vec2 p = local / 120. + vec2(seed * .93, seed * 1.61);
  vec2 warp = vec2(mineralFbm(p * 1.1 + 9.3), mineralFbm(p * 1.1 + vec2(27.1, 3.3))) - .5;
  vec2 q = p + warp * (.5 + .7 * complexity);

  // Green body: mint where thin, emerald, then forest where the stone is dense.
  float density = mineralFbm(q * .9 + 3.);
  float hue = clamp(s.a.x, 0., 1.);
  vec3 mint = mix(vec3(.74, .92, .70), vec3(.68, .92, .80), hue);
  vec3 emerald = mix(vec3(.30, .68, .30), vec3(.16, .64, .44), hue);
  vec3 forest = mix(vec3(.11, .40, .15), vec3(.05, .36, .25), hue);
  vec3 green = mix(mint, emerald, smoothstep(.30, .56, density));
  green = mix(green, forest, smoothstep(.56, .80, density));

  // Milky regions: a crisp core with a soft diffused halo, so the boundary is
  // defined in places and melts into the green in others.
  float milkField = mineralFbm(q * 1.5 + vec2(41., 17.)) + .10 * (mineralFbm(q * 5.5 + 7.) - .5);
  float milkAt = mix(.80, .30, clamp(s.a.w, 0., 1.));
  float core = smoothstep(milkAt, milkAt + mix(.16, .012, sharp), milkField);
  float halo = smoothstep(milkAt - .20, milkAt + .06, milkField);
  float milk = max(core, .42 * halo);
  vec3 milkColour = mix(vec3(.95, .96, .88), vec3(.90, .97, .93), clamp(s.a.y, 0., 1.));
  milkColour *= 1. - .07 * (mineralFbm(q * 6.3 + 59.) - .5) * 2.;

  // Veins: pale threads through the green, branching along ridges.
  float veinField = mineralRidge(q * 2.1 + vec2(13., 67.));
  float veinWidth = mix(.05, .012, sharp);
  float veins = smoothstep(1. - veinWidth * 2.2, 1. - veinWidth * .4, veinField)
    * smoothstep(.3, .6, mineralFbm(q * .8 + 23.)) * clamp(s.c.x, 0., 1.);

  // Inclusions at two depths. The far layer is larger, softer and shifted by
  // the view, which is what makes them read as inside the stone.
  float amount = clamp(s.b.x, 0., 1.);
  float size = mix(1.7, .65, clamp(s.b.y, 0., 1.));
  float soft = mix(.10, .02, sharp);
  vec2 nearP = q * size;
  vec2 farP = (q + parallax * (.05 + .22 * depth)) * size * .72 + 31.;
  float clusterAt = mix(.80, .50, amount);
  float nearCluster = smoothstep(clusterAt, clusterAt + soft + .03, mineralFbm(nearP * 1.9 + 5.));
  float farCluster = smoothstep(clusterAt - .02, clusterAt + .14 + soft, mineralFbm(farP * 1.9 + 77.));
  float branching = smoothstep(.90, .97, mineralRidge(nearP * 3.1 + 19.)) * complexity
    * smoothstep(clusterAt - .25, clusterAt, mineralFbm(nearP * 1.9 + 5.));
  float specks = mineralSpecks(nearP * 9. + 3., (.05 + .25 * amount) * (.4 + .6 * complexity), soft * 1.5 + .03);
  float farSpecks = mineralSpecks(farP * 6. + 47., .04 + .2 * amount, .14);
  float mottled = smoothstep(.55, .75, mineralFbm(nearP * 7.3 + 91.)) * complexity * .35;
  float nearInk = clamp(nearCluster + branching + specks + mottled * nearCluster, 0., 1.);
  float farInk = clamp(farCluster + farSpecks, 0., 1.) * (.35 + .4 * depth);
  float ink = clamp(nearInk + farInk * (1. - nearInk), 0., 1.) * (1. - .85 * core);
  vec3 inkColour = mix(vec3(.10, .34, .10), vec3(.05, .30, .20), clamp(s.a.z, 0., 1.));
  // Clusters are denser at their heart and thin toward the edge.
  inkColour *= 1. - .28 * smoothstep(.2, .8, mineralFbm(nearP * 4.7 + 9.));

  vec3 body = mix(green, milkColour, milk);
  body = mix(body, mix(milkColour, mint, .35), veins * (1. - core) * .8);
  body = mix(body, inkColour, ink);
  float speckle = mineralFineGrain(local, 2.2, pixelWidth);
  body *= 1. + .10 * speckle * (1. - milk);
  float grey = dot(body, vec3(.2126, .7152, .0722));
  body = clamp(mix(vec3(grey), body, clamp(s.e.x, 0., 2.)), 0., 1.);

  // Milk and inclusions are dense; clear green lets the backdrop through.
  float translucency = clamp(s.c.z, 0., 1.);
  float fill = mix(.86 - .42 * translucency, .95, max(milk * .85, ink));
  float scatter = clamp(.15 + .75 * clamp(s.c.w, 0., 1.) + .2 * milk, 0., 1.);
  float polish = clamp(s.e.y, 0., 1.);
  // A broad soft highlight across the polished face.
  float band = dot(local / 120., vec2(.50, .86)) + .35 * (density - .5);
  float gloss = polish * .055 * pow(.5 + .5 * sin(band * 2.4 + seed), 6.) * (1. - .5 * ink);
  return MineralBody(body, vec3(.80, 1., .88) * (.45 + .9 * polish), fill, scatter, 1., gloss);
}
// --- end of JadeGL and PatinaGL detail -------------------------------------

#include "crystal-plates.glsl"

// Conchoidal fracture: shell-shaped ripple fronts spreading from scattered
// impact points, as on a broken face of glass. Returns the relief's effect on
// light (x, a multiplier around 1) and gloss (y), and how far the ripples
// bend the transmitted backdrop (bend, px).
vec2 mineralConchoidal(vec2 p, float amount, out vec2 bend) {
  vec2 q = p * .55 + 41.;
  vec2 cell = floor(q);
  float nearest = 8.;
  vec2 offset = vec2(0.), id = vec2(0.);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 c = cell + vec2(float(i), float(j));
      vec2 site = c + .5 + .9 * (vec2(mineralHash(c + 1.7), mineralHash(c + 9.3)) - .5);
      float distance = length(site - q);
      if (distance < nearest) { nearest = distance; offset = q - site; id = c; }
    }
  }
  float h = mineralHash(id + 6.);
  vec2 away = normalize(offset + vec2(.001));
  float sector = smoothstep(-.2, .5, dot(away, vec2(cos(6.2831853 * h), sin(6.2831853 * h))));
  float ripple = sin(nearest * 28. - 4. * h) * sector * (1. - smoothstep(.4, .9, nearest));
  bend = away * ripple * amount * 7.;
  return vec2(1. + .22 * ripple * amount * dot(away, vec2(.54, .84)),
              .04 * amount * sector * pow(max(0., ripple), 6.));
}

vec3 mineralLinearSample(vec2 point, vec2 size) {
  return lgOpticalBackdropLinear(clamp(point / size, 0., 1.));
}

vec3 shadeMineral(vec2 local, float edgeDistance, vec2 normal, float pixelWidth,
                  vec2 screen, vec2 backdropSize, int profile, float bevel,
                  float refractionBand, float bezel, vec2 chromaticOffset,
                  float refraction, float viewAngle, vec3 amberSettings, vec4 flecks,
                  vec4 gemstone,
                  float seed, MineralDetail detail) {
  MineralOptics optics = mineralOptics(profile);
  bool ruby = profile == RUBY;
  float edge = bevel > 0. ? 1. - smoothstep(0., bevel, -edgeDistance) : 0.;
  float rim = bezel > 0. ? 1. - smoothstep(.022 * bezel, .1125 * bezel, -edgeDistance) : 0.;
  vec2 p = local / 72.;
  vec2 broadScale = profile == AMBER ? vec2(.66,.86) : vec2(1.);
  float broad = mineralGrain(p * broadScale + vec2(8.,19.));
  float fine = mineralGrain(p * 2.6 + vec2(31.,6.));
  float depth = .76 + .49 * (.68 * broad + .32 * fine);
  vec2 flow = vec2(broad - .5, fine - .5);
  AmberInclusion inclusions = AmberInclusion(vec3(1.), vec3(0.), vec2(0.));
  if (profile == AMBER && amberSettings.x > 0.) {
    vec3 settings = clamp(amberSettings, vec3(0.,.5,0.), vec3(2.,1.55,1.));
    float angle = clamp(viewAngle, -1., 1.);
    AmberInclusion near = amberLayer(local, pixelWidth, angle, settings, false);
    AmberInclusion far = amberLayer(local, pixelWidth, angle, settings, true);
    inclusions = AmberInclusion(near.transmission * far.transmission,
      near.scatter + near.transmission * far.scatter, near.bend + far.bend);
  }
  float incidence = 1.44 * refractionBand * (.75 + .25 * refractionBand);
  float refractedAngle = asin(sin(incidence) / optics.ior);
  vec2 offset = normal * tan(incidence - refractedAngle) * (16. + 8. * depth) + flow * 5.;
  // ObsidianGL keeps its geology settings in the second and third groups:
  // b = (variant, scale, banding, translucency), c = (polish, fracture).
  vec2 shell = vec2(1., 0.);
  if (profile == OBSIDIAN && detail.c.y > 0.) {
    vec2 shellBend;
    shell = mineralConchoidal(p, clamp(detail.c.y, 0., 1.), shellBend);
    offset += shellBend;
  }
  bool detailed = profile == JADE || profile == PATINA;
  if (detailed) refraction *= clamp(detail.d.y, 0., 2.);
  vec2 displaced = screen + max(0., refraction) * (offset + inclusions.bend);
  vec2 overhang = max(-displaced, displaced - backdropSize);
  vec2 lookup = mix(displaced, screen, smoothstep(0., 8., max(overhang.x, overhang.y)));
  vec2 uv = lookup / backdropSize;
  vec3 direct = max(lgOpticalDecode(lgSplitOpticalBackdrop(lgOpticalBackdrop(uv), uv, chromaticOffset)), 0.);
  vec3 rear = direct;
  if (optics.scatter > 0.) {
    vec2 d = vec2(4.2, 2.8) * depth;
    vec3 diffuse = .5 * (mineralLinearSample(lookup + d, backdropSize)
      + mineralLinearSample(lookup - d, backdropSize));
    rear = mix(direct, diffuse, optics.scatter);
  }
  float frost = detailed ? clamp(detail.d.z, 0., 12.) : 0.;
  if (frost > 0.) {
    // Frost: four more taps on a rotated cross, wide enough to blur detail.
    vec2 fx = vec2(frost, frost * .38), fy = vec2(-frost * .38, frost);
    vec3 blurred = .25 * (mineralLinearSample(lookup + fx, backdropSize) + mineralLinearSample(lookup - fx, backdropSize)
      + mineralLinearSample(lookup + fy, backdropSize) + mineralLinearSample(lookup - fy, backdropSize));
    rear = mix(rear, blurred, .8);
  }

  vec3 body = optics.body;
  vec3 internal = vec3(0.);
  float fill = optics.fill;
  float surfaceLight = 1.;
  float gloss = 0.;
  switch (profile) {
    case JADE: {
      MineralBody stone = jadeBody(local, pixelWidth, seed, normal * edge + vec2(viewAngle, 0.), detail);
      body = stone.body;
      fill = stone.fill;
      optics.sheen = stone.sheen;
      surfaceLight = stone.light;
      gloss = stone.gloss;
      if (stone.scatter > 0.) {
        vec2 d = vec2(5.5, 3.6) * depth * (.4 + stone.scatter);
        rear = mix(rear, .5 * (mineralLinearSample(lookup + d, backdropSize)
          + mineralLinearSample(lookup - d, backdropSize)), stone.scatter * .7);
      }
      break;
    }
    case PATINA: {
      MineralBody metal = patinaBody(local, pixelWidth, seed, detail);
      body = metal.body;
      fill = metal.fill;
      optics.sheen = metal.sheen;
      surfaceLight = metal.light;
      gloss = metal.gloss;
      break;
    }
    case SAPPHIRE:
    case RUBY: {
      vec2 lattice = mat2(.94,.34,-.34,.94) * p * 1.52 + .85 * flow;
      vec2 cell = floor(lattice);
      vec2 seed = vec2(mineralHash(cell), mineralHash(cell + 23.));
      vec2 localCut = fract(lattice) - .5 - (seed - .5) * .25;
      vec2 cut = abs(localCut * vec2(1.09,.88));
      float facet = max(cut.x, .64 * cut.x + .82 * cut.y);
      float grain = gemGrainSize(seed.y, gemstone);
      float reach = min(.37, .31 * grain);
      float inclusion = (1. - smoothstep(.14 * grain, reach, facet)) * smoothstep(.25,.77,seed.x);
      float zoning = .5 + .5 * cos(9. * dot(p,vec2(.54,-.61)) + 1.5 * broad);
      body = mix(ruby ? vec3(.23,.018,.060) : vec3(.055,.14,.36),
                 ruby ? vec3(.68,.068,.13) : vec3(.12,.31,.64),
                 .38 * zoning + .62 * inclusion);
      float backdropLight = dot(direct, vec3(.2126,.7152,.0722));
      internal = lgFleckColor(ruby ? vec3(.36,.013,.042) : vec3(.018,.064,.39), lattice, localCut, 2. * reach,
        seed.y, inclusion, backdropLight, flecks, true) * inclusion * fine;
      if (gemstone.z > 0.) {
        float view = viewAngle + .33 * normal.x * edge;
        internal += gemFleckFlash(view, seed.y, ruby) * inclusion * gemstone.z * .28;
      }
      break;
    }
    case AMBER: {
      float ribbons = mineralGrain(vec2(.72 * p.x + .36 * fine, 1.35 * p.y + .25 * p.x));
      float swirls = smoothstep(.12,.88,.72 * broad + .28 * ribbons);
      body = mix(vec3(.60,.28,.075), vec3(.92,.60,.16), swirls);
      body = mix(body, vec3(1.,.78,.28), .54 * smoothstep(.49,.90,swirls));
      optics.absorption = mix(vec3(.34,.95,2.45), vec3(.12,.54,1.71), swirls);
      fill -= .12 * swirls;
      break;
    }
    case LABRADORITE: {
      internal = labradoriteFlash(local, pixelWidth, seed, viewAngle + .41 * normal.x * edge, body, fill);
      break;
    }
    case OBSIDIAN: {
      float banding = 2. * clamp(detail.b.z, 0., 1.);
      float flowLine = pow(.5 + .5 * sin(5. * p.y + 3.3 * broad + 1.7 * p.x), 6.);
      body += vec3(.08,.075,.07) * flowLine * fine * banding;
      // Thin regions, at the bevel and where the flow thins out, let a smoky
      // brown light through.
      float thin = clamp(detail.b.w, 0., 1.) * max(edge, .7 * smoothstep(.62, .92, broad));
      depth *= 1. - .6 * thin;
      fill -= .3 * thin;
      optics.absorption = mix(optics.absorption, vec3(1.15, 1.35, 1.7), thin);
      surfaceLight = shell.x;
      gloss = shell.y + .05 * pow(clamp(detail.c.x, 0., 1.), 3.) * flowLine;
      break;
    }
    case FLUORITE: {
      float layers = fract(.61 * p.x - 1.4 * p.y + .24 * broad);
      float stratum = smoothstep(.12,.29,layers) * (1. - smoothstep(.63,.87,layers));
      vec3 pale = mix(vec3(.69,.84,.96), vec3(.86,.96,.76), fine);
      body = mix(pale, vec3(.81,.69,.93), stratum * .88);
      fill -= .14 * (1. - stratum);
      break;
    }
    case AGATE: {
      vec2 origin = vec2(1.7,-.75);
      float ring = length((p - origin) * vec2(.72,1.12)) + .19 * broad + .07 * fine;
      float rings = .5 + .5 * cos(23. * ring);
      float hairline = pow(.5 + .5 * cos(46. * ring + .54), 9.);
      body = mix(vec3(.76,.57,.38), vec3(.94,.89,.82), smoothstep(.19,.83,rings));
      body += .05 * hairline;
      fill -= .20 * (1. - rings);
      break;
    }
  }

  vec3 lightWeights = vec3(.2126,.7152,.0722);
  float illumination = dot(rear, lightWeights);
  if (detailed) fill *= clamp(detail.d.x, 0., 1.);
  vec3 color = body * body * surfaceLight * (fill + .19 * illumination) + gloss +
    rear * exp(-optics.absorption * depth) * (1. - fill);
  color += internal * (.61 + .39 * illumination);
  if (profile == SAPPHIRE || ruby) {
    color = gemEmbeddedInclusions(color, local, pixelWidth, viewAngle + .33 * normal.x * edge,
      gemstone.w, ruby ? vec3(.85,.15,.31) : vec3(.14,.37,.87));
  }
  if (profile == AMBER) {
    color = color * inclusions.transmission + inclusions.scatter * (.59 + .41 * illumination);
  }
  float f0 = (optics.ior - 1.) / (optics.ior + 1.);
  float fresnel = mix(f0 * f0, 1., pow(1. - cos(incidence), 5.));
  float key = max(0., dot(normal, vec2(-.54,-.84)));
  color += optics.sheen * (.22 + .78 * key * key)
    * (.35 * fresnel * edge + (.34 + .50 * fresnel) * rim);

  bool pale = profile == JADE || profile == FLUORITE || profile == AGATE;
  float lum = dot(color, lightWeights);
  // Jade keeps its dark inclusions: a lower floor than the other pale stones,
  // lifted by scaling so they stay deep green and do not turn grey.
  float floorLight = profile == JADE ? .17 : pale ? .36 : .008;
  if (profile == JADE) {
    color = max(color, vec3(.004, .016, .006)) * max(1., floorLight / max(lum, .0001));
  } else {
    color += max(0., floorLight - lum);
  }
  lum = max(lum, floorLight);
  if (profile == AMBER) {
    // Compress the resin's luminance gradually, preserving variation in the
    // gold while keeping the interior dark enough for white UI text.
    float excess = max(0., lum - .105);
    float compressed = min(lum, .105) + (.096 + .34 * rim) * (1. - exp(-7.5 * excess));
    color *= min(1., compressed / lum);
  } else {
    // Give verdigris and labradorescence room above the dark stone base.
    float limit = profile == PATINA ? .27 : profile == LABRADORITE ? .23 : .155;
    float ceiling = pale ? 1. : limit + .31 * rim;
    color *= min(1., ceiling / lum);
  }
  return clamp(color, 0., 1.);
}
