// SPDX-License-Identifier: AGPL-3.0-or-later
// Gem Cut: facet geometry that any optical material can wear.
//
// A cut is a convex crown built from planes. Every plane is tangent to the
// stone's outline at its own azimuth and leans by the slope of its ring
// (table, star, bezel, upper girdle and so on), so the visible facet at a
// point is the lowest plane there: height = min(planes). Each facet therefore
// has an exact surface normal. That normal bends the backdrop lookup before
// the material shades (refraction), and then drives Fresnel reflection, a
// pavilion bounce with total internal reflection, per-wavelength dispersion
// and the specular response. The material underneath is never replaced.
//
// Uniform packing
//   opticalCut        x cut (0 = none), y stone height in logical px (0 = one
//                     stone fitted to the surface), z facet depth (slope
//                     multiplier), w orientation in radians
//   opticalCutOptics  x facet sharpness, y internal reflection strength,
//                     z dispersion strength, w unused
// All lengths are logical pixels, +Y down. The light comes from the top left,
// as in every other material.

const int GEM_CUT_NONE = 0;
const int GEM_CUT_ROUND = 1;
const int GEM_CUT_PRINCESS = 2;
const int GEM_CUT_EMERALD = 3;
const int GEM_CUT_ASSCHER = 4;
const int GEM_CUT_CUSHION = 5;
const int GEM_CUT_RADIANT = 6;
const int GEM_CUT_OVAL = 7;
const int GEM_CUT_PEAR = 8;
const int GEM_CUT_MARQUISE = 9;
const int GEM_CUT_HEART = 10;
const int GEM_CUT_ROSE = 11;
const int GEM_CUT_TRILLION = 12;
const int GEM_CUT_BAGUETTE = 13;
const int GEM_CUT_HEXAGONAL = 14;
const int GEM_CUT_RAW = 15;
const int GEM_CUT_IRREGULAR = 16;

// Outline kinds. Shapes are measured with a half height of 1.
const int GEM_OUTLINE_ELLIPSE = 0;  // a: half width
const int GEM_OUTLINE_OCTAGON = 1;  // a: half width, b: corner cut
const int GEM_OUTLINE_CUSHION = 2;  // a: half width, b: corner radius
const int GEM_OUTLINE_PEAR = 3;     // a: tip distance from the round end's centre
const int GEM_OUTLINE_NAVETTE = 4;  // a: tip distance from the centre
const int GEM_OUTLINE_TRIANGLE = 5; // b: rounding of the sides
const int GEM_OUTLINE_HEXAGON = 6;
const int GEM_OUTLINE_LOBE = 7;     // heart lobe: circle centre xy and radius, tip below

struct GemCutSpec {
  int outline;
  vec2 shape;       // outline parameters a, b
  float table;      // radial position where the table ends; 0 means a pointed apex
  vec3 count;       // facets per ring, innermost first; 0 leaves the ring out
  vec3 slope;       // rise per unit of radius for each ring
  vec2 breaks;      // where ring 1 gives way to ring 2, and ring 2 to ring 3
  vec3 twist;       // angular offset of each ring, in facet widths
  float aspect;     // width / height of the stone, for tiling and fitting
};

struct GemFacet {
  vec3 normal;      // unit surface normal, +Z towards the viewer
  float height;     // crown height in stone units, 0 at the girdle
  float id;         // stable random value for this facet, 0..1
  float junction;   // distance to the nearest facet junction in logical px
  float unit;       // logical px per stone unit (half the stone height)
};

GemCutSpec gemCutSpec(int cut) {
  // Slopes approximate real crown angles: star 20–25°, bezel 33–35°,
  // upper girdle 40–45°; step cuts rise in three steps of 22°, 35° and 45°.
  GemCutSpec s = GemCutSpec(GEM_OUTLINE_ELLIPSE, vec2(1., 0.), .55, vec3(8., 8., 16.),
    vec3(.40, .68, .95), vec2(.72, .88), vec3(.5, 0., .5), 1.);
  if (cut == GEM_CUT_PRINCESS) {
    s.outline = GEM_OUTLINE_OCTAGON; s.shape = vec2(1., 0.);
    s.table = .58; s.count = vec3(4., 8., 16.); s.twist = vec3(.5, 0., .5);
    s.slope = vec3(.38, .70, 1.02); s.breaks = vec2(.74, .90);
  } else if (cut == GEM_CUT_EMERALD || cut == GEM_CUT_ASSCHER || cut == GEM_CUT_BAGUETTE) {
    bool emerald = cut == GEM_CUT_EMERALD;
    bool baguette = cut == GEM_CUT_BAGUETTE;
    s.outline = GEM_OUTLINE_OCTAGON;
    s.shape = baguette ? vec2(2.4, 0.) : emerald ? vec2(1.42, .30) : vec2(1., .38);
    s.aspect = s.shape.x;
    s.table = baguette ? .46 : emerald ? .52 : .48;
    s.count = baguette ? vec3(4.) : vec3(8.);
    s.twist = vec3(0.);
    s.slope = vec3(.40, .70, 1.0);
    s.breaks = baguette ? vec2(.66, .84) : vec2(.70, .86);
  } else if (cut == GEM_CUT_CUSHION) {
    s.outline = GEM_OUTLINE_CUSHION; s.shape = vec2(1.06, .42); s.aspect = 1.06;
    s.table = .52; s.count = vec3(8., 8., 16.);
  } else if (cut == GEM_CUT_RADIANT) {
    s.outline = GEM_OUTLINE_OCTAGON; s.shape = vec2(1.22, .26); s.aspect = 1.22;
    s.table = .54; s.count = vec3(8., 16., 16.); s.twist = vec3(0., .5, 0.);
    s.slope = vec3(.42, .72, 1.0);
  } else if (cut == GEM_CUT_OVAL) {
    s.shape = vec2(1.38, 0.); s.aspect = 1.38;
  } else if (cut == GEM_CUT_PEAR) {
    s.outline = GEM_OUTLINE_PEAR; s.shape = vec2(1.75, 0.); s.aspect = 1.375;
  } else if (cut == GEM_CUT_MARQUISE) {
    s.outline = GEM_OUTLINE_NAVETTE; s.shape = vec2(2.05, 0.); s.aspect = 2.05;
    s.count = vec3(8., 8., 16.);
  } else if (cut == GEM_CUT_HEART) {
    s.outline = GEM_OUTLINE_LOBE; s.aspect = 1.08;
    s.table = .50; s.count = vec3(8., 8., 16.);
  } else if (cut == GEM_CUT_ROSE) {
    // No table: six triangles meet at the apex, then two rows of twelve.
    s.table = 0.; s.count = vec3(6., 12., 12.); s.twist = vec3(0., .5, 0.);
    s.slope = vec3(.55, .80, 1.08); s.breaks = vec2(.50, .80);
  } else if (cut == GEM_CUT_TRILLION) {
    s.outline = GEM_OUTLINE_TRIANGLE; s.shape = vec2(1., .82); s.aspect = 1.15;
    s.table = .50; s.count = vec3(3., 6., 12.); s.twist = vec3(.25, 0., .5);
    s.slope = vec3(.40, .70, 1.0);
  } else if (cut == GEM_CUT_HEXAGONAL) {
    s.outline = GEM_OUTLINE_HEXAGON; s.aspect = 1.155;
    s.table = .56; s.count = vec3(6., 6., 12.); s.twist = vec3(0., .5, 0.);
  }
  return s;
}

// Support function of the outline: the distance from the centre to the
// tangent line whose outward normal is d. Planes tangent at d stay convex.
float gemSupport(GemCutSpec s, vec2 d) {
  vec2 a = abs(d);
  if (s.outline == GEM_OUTLINE_OCTAGON) {
    float c = s.shape.y;
    return max(s.shape.x * a.x + (1. - c) * a.y, (s.shape.x - c) * a.x + a.y);
  }
  if (s.outline == GEM_OUTLINE_CUSHION) {
    float r = s.shape.y;
    return (s.shape.x - r) * a.x + (1. - r) * a.y + r;
  }
  if (s.outline == GEM_OUTLINE_PEAR) return max(1., s.shape.x * d.x);   // hull of a disc and the tip
  if (s.outline == GEM_OUTLINE_NAVETTE) return max(1., s.shape.x * a.x); // hull of a disc and two tips
  if (s.outline == GEM_OUTLINE_TRIANGLE) {
    float vertex = max(max(-d.y, dot(d, vec2(.866, .5))), dot(d, vec2(-.866, .5))) * 1.15;
    return max(vertex, s.shape.y * .62);
  }
  if (s.outline == GEM_OUTLINE_HEXAGON) {
    float vertex = max(max(a.x, dot(a, vec2(.5, .866))), 0.);
    return vertex * 1.155;
  }
  if (s.outline == GEM_OUTLINE_LOBE) {
    // shape holds the lobe centre; the radius and the shared tip are fixed.
    return max(dot(s.shape, d) + .60, dot(vec2(0., 1.02), d));
  }
  return sqrt(s.shape.x * s.shape.x * d.x * d.x + d.y * d.y);
}

float gemHash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}

// The two lowest planes at p: the visible facet and its nearest neighbour.
struct GemPlanes {
  float h1; vec2 g1; float id1;
  float h2; vec2 g2;
};

void gemConsider(inout GemPlanes best, float h, vec2 g, float id) {
  if (h < best.h1) {
    best.h2 = best.h1; best.g2 = best.g1;
    best.h1 = h; best.g1 = g; best.id1 = id;
  } else if (h < best.h2) {
    best.h2 = h; best.g2 = g;
  }
}

GemPlanes gemCrown(GemCutSpec s, vec2 p, float seed) {
  GemPlanes best = GemPlanes(1e5, vec2(0.), 0., 1e5, vec2(0.));
  // Heights at which each ring is tangent: the last ring reaches 0 at the
  // girdle, and each inner ring meets its outer neighbour at its break.
  int rings = s.count.z > 0. ? 3 : s.count.y > 0. ? 2 : 1;
  vec3 c = vec3(0.);
  if (rings == 3) {
    c.z = s.slope.z;
    c.y = c.z - (s.slope.z - s.slope.y) * s.breaks.y;
    c.x = c.y - (s.slope.y - s.slope.x) * s.breaks.x;
  } else if (rings == 2) {
    c.y = s.slope.y;
    c.x = c.y - (s.slope.y - s.slope.x) * s.breaks.y;
  } else {
    c.x = s.slope.x;
  }
  // id1 holds the facet's index while searching (-1 for the table) and
  // becomes its hash at the end, so only the winner is hashed.
  if (s.table > 0.) gemConsider(best, c.x - s.slope.x * s.table, vec2(0.), -1.);
  for (int r = 0; r < 3; r++) {
    if (r >= rings) break;
    float n = s.count[r];
    // Step the facet direction by a rotation instead of a sine and cosine
    // per facet.
    float step_ = 6.2831853 / n;
    float start = step_ * s.twist[r];
    vec2 d = vec2(cos(start), sin(start));
    mat2 turn = mat2(cos(step_), sin(step_), -sin(step_), cos(step_));
    for (int k = 0; k < 16; k++) {
      if (float(k) >= n) break;
      vec2 g = -s.slope[r] * d / gemSupport(s, d);
      gemConsider(best, c[r] + dot(g, p), g, float(r * 16 + k));
      d = turn * d;
    }
  }
  best.id1 = best.id1 < 0. ? gemHash(vec2(seed, 7.))
                           : gemHash(vec2(best.id1 + seed, seed * .37 + 3.));
  return best;
}

// Raw crystals: a cluster of hexagonal pyramids, one per cell, that grow
// through each other. A crystal's surface is the lowest of its six faces and
// the cluster shows the highest crystal at each point.
GemPlanes gemRawCrystals(vec2 p, float seed) {
  GemPlanes best = GemPlanes(-1e5, vec2(0.), 0., -1e5, vec2(0.));
  float inner = 1e5; // gap to the next face inside the winning crystal
  vec2 cell = floor(p);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 id = cell + vec2(float(i), float(j));
      vec2 q = p - (id + .2 + .6 * vec2(gemHash(id + seed), gemHash(id + seed + 17.)));
      float spin = 6.2831853 * gemHash(id + 59.);
      float slope = mix(1.1, 2.1, gemHash(id + 73.));
      float top = mix(.55, 1.35, gemHash(id + 31.));
      float h1 = 1e5, h2 = 1e5;
      vec2 g1 = vec2(0.);
      float face = 0.;
      for (int k = 0; k < 6; k++) {
        float angle = spin + 1.0471976 * float(k);
        vec2 g = -slope * vec2(cos(angle), sin(angle));
        float h = top + dot(g, q);
        if (h < h1) { h2 = h1; h1 = h; g1 = g; face = float(k); }
        else if (h < h2) { h2 = h; }
      }
      if (h1 > best.h1) {
        best.h2 = best.h1; best.g2 = best.g1;
        best.h1 = h1; best.g1 = g1; best.id1 = gemHash(id + vec2(face * 3.1, seed));
        inner = h2 - h1;
      } else if (h1 > best.h2) {
        best.h2 = h1;
      }
    }
  }
  // Report the nearer junction, inside the crystal or with its neighbour,
  // as a height gap above the visible face.
  float outer = best.h1 - best.h2;
  best.h2 = best.h1 + min(inner, outer);
  return best;
}

// Irregular facets: one flat plane per cell, like a knapped surface.
GemPlanes gemIrregular(vec2 p, float seed) {
  vec2 cell = floor(p);
  float f1 = 8., f2 = 8.;
  vec2 nearest = vec2(0.), site1 = vec2(0.), site2 = vec2(0.);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 id = cell + vec2(float(i), float(j));
      vec2 site = id + .5 + .9 * (vec2(gemHash(id + seed), gemHash(id + seed + 17.)) - .5);
      float d = length(site - p);
      if (d < f1) { f2 = f1; site2 = site1; f1 = d; nearest = id; site1 = site; }
      else if (d < f2) { f2 = d; site2 = site; }
    }
  }
  vec2 tilt = (vec2(gemHash(nearest + 43.), gemHash(nearest + 61.)) - .5) * 1.4;
  // Distance to the bisector between the two nearest sites.
  vec2 axis = site2 - site1;
  float border = abs(dot(p - .5 * (site1 + site2), axis)) / max(length(axis), 1e-4);
  float height = .6 + dot(tilt, p - site1);
  return GemPlanes(height, tilt, gemHash(nearest + vec2(seed, 5.)), height + border * 1.2, vec2(0.));
}

GemFacet gemCutFacet(vec2 local, vec2 size, float pixelWidth, vec4 cut, vec4 cutOptics) {
  int kind = int(cut.x + .5);
  GemCutSpec spec = gemCutSpec(kind);
  float c = cos(cut.w), s = sin(cut.w);
  vec2 q = mat2(c, s, -s, c) * (local - size * .5);
  float depth = clamp(cut.z, 0., 2.);
  bool natural = kind == GEM_CUT_RAW || kind == GEM_CUT_IRREGULAR;
  vec2 p;
  vec2 stretch = vec2(1.);
  float unit;
  float seed = 0.;
  if (cut.y <= 0.) {
    // One stone fitted to the surface. Round, oval and step outlines take the
    // surface's proportions; fixed shapes are stretched to fill it.
    unit = max(size.y * .5, 1.);
    float surfaceAspect = size.x / max(size.y, 1.);
    if (natural) {
      unit = max(min(size.x, size.y) * .25, 8.);
    } else if (spec.outline == GEM_OUTLINE_ELLIPSE || spec.outline == GEM_OUTLINE_OCTAGON
        || spec.outline == GEM_OUTLINE_CUSHION) {
      spec.shape.x = surfaceAspect;
      if (spec.outline != GEM_OUTLINE_ELLIPSE) spec.shape.y = min(spec.shape.y, .45 * min(1., surfaceAspect));
    } else {
      stretch.x = spec.aspect / max(surfaceAspect, .01);
    }
    p = q / unit * stretch * 1.02;
  } else {
    // A field of stones. Rows are offset by half a stone for a denser setting.
    float height = max(cut.y, 8.);
    vec2 cellSize = vec2(height * spec.aspect, height) * 1.08;
    if (natural) cellSize = vec2(height);
    vec2 grid = q / cellSize;
    float row = floor(grid.y);
    if (!natural) grid.x += .5 * mod(row, 2.);
    vec2 cell = floor(grid);
    seed = gemHash(cell + 11.) * 61.;
    unit = height * .5;
    p = natural ? q / unit : (fract(grid) - .5) * 2. * vec2(spec.aspect, 1.) * 1.08;
  }
  GemPlanes planes;
  if (natural) {
    float density = kind == GEM_CUT_RAW ? .75 : 1.2;
    // if/else rather than ?: — GLSL ES (WebGL) has no conditional operator on structs.
    if (kind == GEM_CUT_RAW) planes = gemRawCrystals(p * density, seed);
    else planes = gemIrregular(p * density, seed);
    unit /= density;
  } else if (spec.outline == GEM_OUTLINE_LOBE) {
    // Heart: the union of two lobes that share one tip. Each lobe is convex;
    // their union leaves the notch at the top.
    p.y -= .08;
    spec.shape = vec2(-.40, -.30);
    GemPlanes left = gemCrown(spec, p, seed);
    spec.shape = vec2(.40, -.30);
    GemPlanes right = gemCrown(spec, p, seed + 19.);
    bool useLeft = left.h1 >= right.h1;
    GemPlanes other = right;
    planes = left;
    if (!useLeft) { planes = right; other = left; }
    if (other.h1 > planes.h2) { planes.h2 = other.h1; planes.g2 = other.g1; }
    // The valley between the lobes is a junction as well.
    float gap = abs(left.h1 - right.h1);
    if (gap < planes.h2 - planes.h1) { planes.h2 = planes.h1 + gap; planes.g2 = other.g1; }
  } else {
    planes = gemCrown(spec, p, seed);
  }
  // Gradients in surface units, undoing any stretch of the outline.
  vec2 g1 = planes.g1 * stretch * depth;
  vec2 g2 = planes.g2 * stretch * depth;
  vec3 n1 = normalize(vec3(-g1, 1.));
  vec3 n2 = normalize(vec3(-g2, 1.));
  float gap = kind == GEM_CUT_IRREGULAR ? (planes.h2 - planes.h1) / 1.2
    : (planes.h2 - planes.h1) / max(length(planes.g2 - planes.g1), 1e-3);
  float junction = abs(gap) * unit / max(length(stretch), .5) * 1.41421;
  // Sharp facets meet in a crisp line one pixel wide; soft ones round over.
  float soft = mix(7., .5, clamp(cutOptics.x, 0., 1.)) + .8 * pixelWidth;
  float blend = .5 + .5 * smoothstep(0., soft, junction);
  vec3 normal = normalize(mix(n2, n1, blend));
  // Back from the cut's orientation to the surface's axes.
  normal.xy = normal.xy * mat2(c, s, -s, c);
  // Between stones in a field there is no crown: the setting is flat.
  float crown = natural || cut.y <= 0. ? 1. : smoothstep(-.02, .02, planes.h1);
  normal = normalize(mix(vec3(0., 0., 1.), normal, crown));
  return GemFacet(normal, max(planes.h1, 0.) * depth, planes.id1, junction, unit);
}

// Index of refraction, dispersion (n_F − n_C), clarity (how much light
// travels through) and metalness of each optical model, in model order.
vec4 gemMaterialOptics(int model) {
  switch (model) {
    case 1: return vec4(1.50, .008, .95, 0.);   // LiquidGL
    case 2: return vec4(1.45, .007, .45, 0.);   // Milky OpalGL
    case 3: return vec4(1.45, .007, .35, 0.);   // Black OpalGL
    case 4: return vec4(1.66, .010, .30, 0.);   // JadeGL
    case 5: return vec4(1.60, .000, .05, .65);  // PatinaGL
    case 6: return vec4(1.77, .018, .80, 0.);   // SapphireGL
    case 7: return vec4(1.54, .010, .80, 0.);   // AmberGL
    case 8: return vec4(1.56, .010, .40, 0.);   // LabradoriteGL
    case 9: return vec4(1.49, .010, .45, 0.);   // ObsidianGL
    case 10: return vec4(1.43, .007, .75, 0.);  // FluoriteGL
    case 11: return vec4(1.54, .013, .35, 0.);  // AgateGL
    case 12: return vec4(1.77, .018, .80, 0.);  // RubyGL
    case 13: return vec4(1.35, .006, .70, 0.);  // SlimeGL
    case 14: return vec4(1.33, .006, .85, 0.);  // RiptideGL
    case 15: return vec4(1.50, .008, .40, 0.);  // RetroGL
    case 16: return vec4(2.42, .044, 1.0, 0.);  // DiamondGL
    case 17: return vec4(1.58, .014, .80, 0.);  // EmeraldGL
    case 18: return vec4(1.55, .013, .90, 0.);  // AmethystGL
    case 19: return vec4(1.58, .014, .95, 0.);  // AquamarineGL
    case 20: return vec4(1.62, .014, .95, 0.);  // TopazGL
    case 21: return vec4(1.76, .027, .80, 0.);  // GarnetGL
    case 22: return vec4(1.63, .017, .85, 0.);  // TourmalineGL
    case 23: return vec4(1.75, .015, .85, 0.);  // AlexandriteGL
    case 24: return vec4(1.55, .013, .95, 0.);  // CitrineGL
    case 25: return vec4(1.55, .013, .97, 0.);  // QuartzGL
    case 26: return vec4(1.55, .013, .55, 0.);  // RoseQuartzGL
    case 27: return vec4(1.55, .013, .85, 0.);  // SmokyQuartzGL
    case 28: return vec4(1.49, .010, .35, 0.);  // SnowflakeObsidianGL
    case 29: return vec4(1.49, .010, .45, 0.);  // RainbowObsidianGL
    case 30: return vec4(1.49, .010, .75, 0.);  // MoldaviteGL
    case 31: return vec4(1.50, .010, .35, 0.);  // TektiteGL
    case 32: return vec4(1.46, .008, .70, 0.);  // LibyanDesertGlassGL
    case 33: return vec4(1.50, .008, .03, 0.);  // PumiceGL
    case 34: return vec4(1.55, .012, .25, 0.);  // GraniteGL
    case 35: return vec4(1.58, .017, .45, 0.);  // MarbleGL
    case 36: return vec4(1.60, .010, .05, 0.);  // BasaltGL
    case 37: return vec4(1.58, .010, .05, 0.);  // SlateGL
    case 38: return vec4(1.55, .010, .05, 0.);  // SandstoneGL
    case 39: return vec4(1.60, .017, .15, 0.);  // TravertineGL
    case 40: return vec4(1.55, .013, .60, 0.);  // OnyxGL
    case 41: return vec4(1.80, .020, .05, 0.);  // MalachiteGL
    case 42: return vec4(1.50, .010, .10, 0.);  // LapisLazuliGL
    case 43: return vec4(1.54, .013, .20, 0.);  // TigerEyeGL
    case 44: return vec4(1.54, .013, .05, 0.);  // JasperGL
    case 45: return vec4(1.55, .013, .55, 0.);  // GeodeGL
    case 46: return vec4(2.00, .000, 0., 1.);   // PyriteGL
    case 47: return vec4(2.00, .000, 0., 1.);   // BismuthGL
    default: return vec4(1.50, .008, .60, 0.);
  }
}

// A simple studio around the stone: a soft key light at the top left, a
// dimmer fill at the right, brighter above than below. Real stones get their
// pattern of bright and dark facets from such surroundings; the backdrop alone
// is too even to show it.
float gemStudio(vec3 direction) {
  float key = pow(max(dot(direction, normalize(vec3(-.42, -.66, .62))), 0.), 10.) * 1.5;
  float fill = pow(max(dot(direction, normalize(vec3(.75, -.15, .64))), 0.), 6.) * .45;
  float sky = .06 + .22 * smoothstep(-.3, .7, -direction.y);
  return key + fill + sky;
}

float gemSchlick(float cosine, float ior) {
  float f0 = (ior - 1.) / (ior + 1.);
  f0 *= f0;
  return f0 + (1. - f0) * pow(1. - clamp(cosine, 0., 1.), 5.);
}

// Apparent optical depth of the stone under this facet, in logical px.
float gemCutThickness(GemFacet facet) {
  return min(96., facet.unit * (.22 + .34 * clamp(facet.height, 0., 1.5)));
}

// Entry refraction: where the ray through this facet meets the backdrop.
vec2 gemCutEntry(GemFacet facet, float ior, float gain) {
  vec3 t = refract(vec3(0., 0., -1.), facet.normal, 1. / ior);
  return t.xy / max(-t.z, .3) * gemCutThickness(facet) * gain;
}

vec3 gemCutSample(vec2 point, vec2 screenSize) {
  return lgOpticalBackdropLinear(clamp(point / screenSize, 0., 1.));
}

// Light that the facet adds on top of the material: Fresnel reflection of
// the surroundings, light returned by the pavilion (with total internal
// reflection, leakage and dispersion), and the specular highlight.
// color is the material in linear working light; screen is the unrefracted
// backdrop position of this point.
vec3 gemCutOptics(vec3 color, GemFacet facet, vec2 screen, vec2 screenSize, vec4 material,
                  vec4 cutOptics, float gain) {
  vec3 n = facet.normal;
  float ior = material.x;
  float clarity = material.z;
  float metal = material.w;
  float sharp = clamp(cutOptics.x, 0., 1.);
  float internalStrength = clamp(cutOptics.y, 0., 2.);
  float thickness = gemCutThickness(facet) * max(gain, .25);
  vec3 incident = vec3(0., 0., -1.);
  vec3 light = normalize(vec3(-.42, -.66, .62));
  vec3 lightWeights = vec3(.2126, .7152, .0722);

  // Surface reflection. The backdrop stands in for the environment; the
  // mirror direction picks where on it the facet looks.
  float fresnel = mix(gemSchlick(n.z, ior), 1., metal * .65);
  vec3 mirror = reflect(incident, n);
  vec3 environment = gemCutSample(screen + mirror.xy * thickness * 2.4, screenSize);
  float ambient = dot(environment, lightWeights);
  environment = mix(environment, vec3(gemStudio(mirror)) * (.5 + ambient), .5);
  vec3 bodyTint = color / max(dot(color, lightWeights), .02);
  bodyTint = clamp(bodyTint, 0., 3.);

  // The pavilion: real stones mirror the crown at about 41°. Each facet's
  // pavilion partner faces the opposite azimuth, turned by its own seed.
  float azimuth = length(n.xy) > .02 ? atan(n.y, n.x) + 3.14159265 : 6.2831853 * facet.id;
  azimuth += (facet.id - .5) * 1.2;
  float pavilion = .716; // 41°
  vec3 floorNormal = vec3(cos(azimuth) * sin(pavilion), sin(azimuth) * sin(pavilion), -cos(pavilion));
  // Dispersion: the three primaries see slightly different indices. The
  // spread is the material's n_F − n_C, exaggerated so it reads at pixel scale.
  float spread = material.y * clamp(cutOptics.z, 0., 2.) * 4.;
  vec3 returned = vec3(0.);
  float leak = 0.;
  float viewer = 0.;
  for (int channel = 0; channel < 3; channel++) {
    float index = ior + (float(channel) - 1.) * spread;
    vec3 inward = refract(incident, n, 1. / index);
    float cosine = dot(inward, floorNormal);
    float sine2 = 1. - cosine * cosine;
    // Past the critical angle the pavilion reflects everything; below it,
    // only the Fresnel share returns and the rest leaks out of the back.
    float reflectance = sine2 * index * index > 1. ? 1. : gemSchlick(cosine, index);
    vec3 bounced = reflect(inward, floorNormal);
    float exits = smoothstep(.02, .25, bounced.z);
    vec2 path = inward.xy / max(-inward.z, .3) + bounced.xy / max(bounced.z, .3);
    vec3 seen = gemCutSample(screen + path * thickness, screenSize);
    float studio = gemStudio(vec3(bounced.xy, abs(bounced.z))) * (.45 + dot(seen, lightWeights));
    returned[channel] = mix(seen[channel], studio, .45) * reflectance * exits;
    leak += (1. - reflectance * exits) / 3.;
    // A ray that leaves straight up reflects the viewer, which reads dark.
    viewer += smoothstep(.93, .995, bounced.z) / 3.;
  }
  returned *= 1. - .45 * viewer;

  // Specular highlight from the shared top-left key light. Sharper facets
  // give smaller, brighter glints.
  float glint = pow(max(dot(reflect(-light, n), vec3(0., 0., 1.)), 0.), mix(28., 420., sharp));
  vec3 sheen = mix(vec3(1.), bodyTint * .6, metal);
  vec3 specular = sheen * glint * mix(.22, .9, sharp) * (.35 + .65 * max(clarity, metal));

  float carry = clarity * min(internalStrength, 1.6);
  // Each facet faces the light differently; opaque stones show their cut
  // mostly through this shading.
  float lambert = clamp(dot(n, light) / light.z, .45, 1.45);
  float shade = mix(1., lambert, .75 - .45 * clarity);
  vec3 body = color * shade * (1. - fresnel * (1. - metal * .5)) * (1. - .45 * carry);
  // Light that leaks through the pavilion darkens clear stones slightly.
  body *= 1. - .18 * carry * leak;
  vec3 inner = returned * mix(vec3(1.), bodyTint, .75) * carry * .62;
  vec3 reflected = environment * fresnel * mix(vec3(1.), bodyTint * .8, metal);
  vec3 result = body + inner + reflected;

  // Keep the surface readable under the text drawn on it. Only the glints
  // may exceed the material's own brightness by much.
  float before = dot(color, lightWeights);
  float after = dot(result, lightWeights);
  float ceiling = opticalLightInk ? max(before * 1.5, .08) + .10 : 1.;
  float floorLight = opticalLightInk ? 0. : min(before, .55) * .8;
  result *= min(1., ceiling / max(after, 1e-4));
  result += max(0., floorLight - dot(result, lightWeights));
  return result + specular * (opticalLightInk ? .55 : .8);
}
