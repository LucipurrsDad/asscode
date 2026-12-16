// SPDX-License-Identifier: GPL-3.0-or-later
// Geological materials: gemstones, natural glasses and polished rocks.
//
// Each material describes its own body (colour, absorption, coverage,
// scattering, relief and internal light) procedurally; the shared code below
// turns that description into transmitted, scattered and reflected light in
// the same way as the MineralGL stones, so every material answers the same
// lighting, refraction and backdrop. Gem cuts are applied around this by
// gem-cut.glsl and do not depend on the material.
//
// Requires mineral-material.glsl (noise helpers and mineralLinearSample).
// Positions are logical pixels, y down. The key light is at the top left.
//
// Settings
//   geology    x variant, y pattern scale (px), z structure (0..1, inclusion,
//              vein, band or grain contrast; .5 is the material's default),
//              w translucency (0..1, .5 is the material's default)
//   finishing  x polish (0 rough .. 1 mirror, .5 default), y conchoidal fracture

const int GEO_DIAMOND = 0;
const int GEO_EMERALD = 1;
const int GEO_AMETHYST = 2;
const int GEO_AQUAMARINE = 3;
const int GEO_TOPAZ = 4;
const int GEO_GARNET = 5;
const int GEO_TOURMALINE = 6;
const int GEO_ALEXANDRITE = 7;
const int GEO_CITRINE = 8;
const int GEO_QUARTZ = 9;
const int GEO_ROSE_QUARTZ = 10;
const int GEO_SMOKY_QUARTZ = 11;
const int GEO_SNOWFLAKE_OBSIDIAN = 12;
const int GEO_RAINBOW_OBSIDIAN = 13;
const int GEO_MOLDAVITE = 14;
const int GEO_TEKTITE = 15;
const int GEO_LIBYAN_GLASS = 16;
const int GEO_PUMICE = 17;
const int GEO_GRANITE = 18;
const int GEO_MARBLE = 19;
const int GEO_BASALT = 20;
const int GEO_SLATE = 21;
const int GEO_SANDSTONE = 22;
const int GEO_TRAVERTINE = 23;
const int GEO_ONYX = 24;
const int GEO_MALACHITE = 25;
const int GEO_LAPIS = 26;
const int GEO_TIGER_EYE = 27;
const int GEO_JASPER = 28;
const int GEO_GEODE = 29;
const int GEO_PYRITE = 30;
const int GEO_BISMUTH = 31;

// The first geological material in the model order (DiamondGL).
const int LG_GEOLOGY_MODEL = 16;

struct GeoSurface {
  vec3 body;        // substrate colour in display space
  vec3 absorption;  // extinction of transmitted light per unit depth
  vec3 sheen;       // colour of the reflecting interface
  vec3 internal;    // light from inside the stone (flashes, films), linear
  vec2 bend;        // extra displacement of the transmitted backdrop, px
  float fill;       // how much of the pixel is substrate rather than backdrop
  float scatter;    // diffusion of the transmitted backdrop (subsurface)
  float roughness;  // 0 polished .. 1 matte
  float metal;      // 1 for metallic reflection
  float depth;      // optical depth multiplier
  float light;      // relief shading multiplier around 1
  float gloss;      // extra specular, linear light
};

// Light (1), dark (0) or adaptive (-1) surface, so the panel's text colour
// can follow the material. Mirrors GlassMaterials::materialLightness.
int geoLightness(int profile, int variant) {
  switch (profile) {
    case GEO_ROSE_QUARTZ: case GEO_LIBYAN_GLASS: case GEO_PUMICE: case GEO_TRAVERTINE: return 1;
    case GEO_GRANITE: return variant <= 1 ? 1 : 0;
    case GEO_MARBLE: return variant == 1 || variant == 2 ? 0 : 1;
    case GEO_SANDSTONE: return variant == 1 ? 0 : 1;
    case GEO_ONYX: return variant == 0 ? 0 : variant == 1 ? -1 : 1;
    case GEO_JASPER: return variant == 0 ? 0 : 1;
    case GEO_GEODE: return variant == 1 ? 0 : variant == 2 ? 1 : -1;
    case GEO_DIAMOND: case GEO_AQUAMARINE: case GEO_TOPAZ: case GEO_CITRINE: case GEO_QUARTZ:
    case GEO_PYRITE: case GEO_BISMUTH: return -1;
    default: return 0;
  }
}

vec3 geoSpectrum(float t) {
  return clamp(.5 + .5 * cos(6.2831853 * (t + vec3(0., .33, .67))), 0., 1.);
}

// Interference colour of a thin film: optical thickness in waves of red light.
vec3 geoThinFilm(float thickness) {
  return .5 + .5 * cos(6.2831853 * 2. * thickness * vec3(1., 1.226, 1.444));
}

mat2 geoRotation(float angle) {
  float c = cos(angle), s = sin(angle);
  return mat2(c, s, -s, c);
}

// Light reflected back by the stone's internal faces. Each cell is one face
// that mirrors a displaced part of the backdrop; a few catch the light and
// flash. fire spreads the flash into spectral colour.
vec3 geoInternalFaces(vec2 p, vec2 screen, vec2 backdropSize, float view, float reach,
                      float fire, vec3 tint, out vec2 bend) {
  GeoCell cell = geoCells(mat2(.92, .38, -.38, .92) * p, 1.);
  float h = mineralHash(cell.id + 4.1);
  vec2 direction = normalize(cell.offset + vec2(.001)) * (.6 + .8 * h);
  bend = direction * reach * .25;
  vec3 mirrored = mineralLinearSample(screen + direction * reach, backdropSize);
  float flash = pow(abs(cos(6.2831853 * (h + .55 * view))), 10.);
  float seam = 1. - smoothstep(0., .05, cell.f2 - cell.f1);
  vec3 colour = mix(tint, geoSpectrum(h * 2.3 + view * .9 + cell.f1), fire);
  return mirrored * tint * (.35 + .25 * seam) + colour * flash * (.08 + .3 * fire);
}

vec3 shadeGeological(vec2 local, vec2 size, float edgeDistance, vec2 normal, float pixelWidth,
                     vec2 screen, vec2 backdropSize, int profile, float bevel,
                     float refractionBand, float bezel, vec2 chromaticOffset,
                     float refraction, float viewAngle, vec4 geology, vec2 finishing, float seed) {
  int variant = int(geology.x + .5);
  float scale = clamp(geology.y, 16., 320.);
  float structure = 2. * clamp(geology.z, 0., 1.);
  float translucency = clamp(geology.w, 0., 1.);
  float polish = clamp(finishing.x, 0., 1.);
  float fracture = clamp(finishing.y, 0., 1.);

  float edge = bevel > 0. ? 1. - smoothstep(0., bevel, -edgeDistance) : 0.;
  float rim = bezel > 0. ? 1. - smoothstep(.022 * bezel, .1125 * bezel, -edgeDistance) : 0.;
  vec2 p = local / scale + vec2(seed * 1.37, seed * .71);
  float broad = mineralGrain(p + vec2(8., 19.));
  float fine = mineralGrain(p * 2.6 + vec2(31., 6.));
  float depth = .76 + .49 * (.68 * broad + .32 * fine);
  vec2 flow = vec2(broad - .5, fine - .5);
  float view = clamp(viewAngle, -1., 1.) + .33 * normal.x * edge;
  float aa = pixelWidth / scale * 1.5;
  vec2 key = vec2(-.54, -.84);
  vec3 lightWeights = vec3(.2126, .7152, .0722);

  GeoSurface g = GeoSurface(vec3(.5), vec3(1.), vec3(1.), vec3(0.), vec2(0.),
    .5, 0., .2, 0., 1., 1., 0.);
  float ior = 1.55;

  switch (profile) {
    case GEO_DIAMOND: {
      // Colourless, very high index: little body, many bright internal
      // reflections and spectral fire.
      ior = 2.42;
      g.body = vec3(.97, .98, 1.);
      g.absorption = vec3(.02, .02, .03);
      g.fill = .03;
      g.roughness = .02;
      vec2 bend;
      g.internal = 1.6 * geoInternalFaces(p * 1.7, screen, backdropSize, view, 26., .55 + .25 * structure,
        vec3(1.), bend);
      g.bend = bend;
      break;
    }
    case GEO_EMERALD: {
      // Bluish green with a "garden" of veils, fractures and crystals.
      ior = 1.58;
      g.body = vec3(.06, .42, .24);
      g.absorption = vec3(2.3, .32, 1.5) * (.75 + .5 * broad);
      g.fill = .2;
      g.roughness = .08;
      float veils = pow(mineralRidge(p * vec2(2.2, 1.) + flow), 6.);
      float crystals = mineralSpecks(p * 6.5, .22 * structure, .05);
      float garden = clamp((veils * .9 + crystals * .7) * structure, 0., 1.);
      g.body = mix(g.body, vec3(.52, .76, .60), garden * .6);
      g.fill += garden * .42;
      g.scatter = .12 + .5 * garden;
      g.bend = flow * 6. * garden;
      break;
    }
    case GEO_AMETHYST: {
      // Violet with angular colour zoning: deep and pale bands.
      ior = 1.55;
      float chevron = abs(p.x * .6 + .4 * broad) + .8 * p.y;
      float zone = smoothstep(.25, .75, .5 + .5 * cos(chevron * 7. + 1.5 * fine));
      zone = mix(.55, zone, min(structure, 1.5));
      g.body = mix(vec3(.72, .58, .87), vec3(.30, .10, .46), zone);
      g.absorption = mix(vec3(.35, .9, .2), vec3(1.25, 2.7, .6), zone);
      g.fill = .14 + .1 * zone;
      g.roughness = .06;
      break;
    }
    case GEO_AQUAMARINE: {
      // Pale sea blue, very clear, with fine parallel growth tubes.
      ior = 1.58;
      g.body = vec3(.62, .84, .88);
      g.absorption = vec3(.85, .22, .16);
      g.fill = .06;
      g.scatter = .03;
      g.roughness = .03;
      float rows = p.y * 3.1 + .2 * broad;
      float row = floor(rows);
      float across = abs(fract(rows) - .5);
      float segment = floor(p.x * .8 + mineralHash(vec2(row, 3.)) * 7.);
      float present = step(1. - .2 * structure, mineralHash(vec2(row, segment)));
      float tube = present * (1. - smoothstep(.01, .03 + 3. * aa, across));
      g.internal = vec3(.75, .9, .95) * tube * .14;
      g.bend = vec2(0., sign(fract(rows) - .5)) * tube * 3.;
      break;
    }
    case GEO_TOPAZ: {
      // Warm topaz: imperial, golden or sherry.
      ior = 1.62;
      if (variant == 1) {
        g.body = vec3(.98, .78, .35); g.absorption = vec3(.08, .42, 1.8);
      } else if (variant == 2) {
        g.body = vec3(.70, .42, .20); g.absorption = vec3(.38, 1.05, 1.9);
      } else {
        g.body = vec3(.95, .55, .38); g.absorption = vec3(.12, .95, 1.35);
      }
      g.absorption *= .8 + .4 * broad;
      g.fill = .1;
      g.roughness = .04;
      float inclusions = mineralSpecks(p * 7., .08 * structure, .06);
      g.fill += .5 * inclusions;
      g.body = mix(g.body, vec3(.95, .9, .8), inclusions * .5);
      break;
    }
    case GEO_GARNET: {
      // Deep red to burgundy; warm light returns from inside.
      ior = 1.76;
      g.body = vec3(.30, .03, .05);
      g.absorption = vec3(.42, 2.9, 2.4);
      g.fill = .3;
      g.roughness = .05;
      vec2 bend;
      g.internal = geoInternalFaces(p * 1.4, screen, backdropSize, view, 18., .1,
        vec3(1., .32, .16) * (.4 + .3 * structure), bend);
      g.bend = bend * .6;
      break;
    }
    case GEO_TOURMALINE: {
      // Colour zoned across the crystal; pleochroic along its axis.
      ior = 1.63;
      vec2 axis = vec2(.94, .34);
      float across = dot(p, vec2(-axis.y, axis.x));
      float along = dot(p, axis);
      vec3 colour;
      if (variant == 0) {
        float ring = .5 + .5 * cos(6.2831853 * (across * .32 + .12 * broad));
        vec3 green = vec3(.16, .52, .24), white = vec3(.90, .90, .82), pink = vec3(.88, .30, .46);
        colour = ring < .45 ? mix(green, white, smoothstep(.30, .45, ring))
                            : mix(white, pink, smoothstep(.45, .66, ring));
        colour = mix(vec3(.55, .45, .40), colour, min(structure, 1.5) * .67 + .33);
      } else {
        vec3 a = variant == 1 ? vec3(.10, .40, .16) : variant == 2 ? vec3(.70, .10, .32) : vec3(.05, .62, .70);
        vec3 b = variant == 1 ? vec3(.38, .62, .26) : variant == 2 ? vec3(.92, .40, .55) : vec3(.30, .88, .86);
        colour = mix(a, b, smoothstep(.2, .8, .5 + .5 * cos(along * 2.4 + 2. * broad)) * min(structure, 1.5) * .67);
      }
      float pleochroism = smoothstep(-1., 1., view + .6 * dot(normal * edge, axis));
      g.body = colour * mix(1.05, .72, pleochroism);
      g.absorption = (vec3(1.) - colour) * mix(1.1, 2.4, pleochroism) + .1;
      g.fill = .14;
      g.roughness = .05;
      break;
    }
    case GEO_ALEXANDRITE: {
      // Green in cool light, purplish red in warm light. The light here is
      // what the stone sits over: a wide look at the backdrop's colour.
      ior = 1.75;
      vec3 around = .25 * (mineralLinearSample(screen + vec2(64., 0.), backdropSize)
        + mineralLinearSample(screen - vec2(64., 0.), backdropSize)
        + mineralLinearSample(screen + vec2(0., 64.), backdropSize)
        + mineralLinearSample(screen - vec2(0., 64.), backdropSize));
      float lum = dot(around, lightWeights);
      float warmth = clamp((around.r - around.b) / (lum + .05) * 1.4 + .5 + .25 * view, 0., 1.);
      g.body = mix(vec3(.10, .48, .40), vec3(.52, .12, .32), warmth);
      g.absorption = mix(vec3(1.6, .35, .85), vec3(.35, 1.7, .75), warmth);
      g.fill = .2;
      g.roughness = .05;
      break;
    }
    case GEO_CITRINE: {
      ior = 1.55;
      g.body = vec3(.98, .80, .30);
      g.absorption = vec3(.05, .38, 1.55) * (.7 + .6 * broad * structure * .5 + .3 * (1. - structure * .5));
      g.fill = .08;
      g.roughness = .04;
      break;
    }
    case GEO_QUARTZ: {
      // Water clear; optional rutile needles (1) or phantom growth lines (2).
      ior = 1.55;
      g.body = vec3(.95, .96, .97);
      g.absorption = vec3(.03, .03, .025);
      g.fill = .03;
      g.roughness = .02;
      float amount = structure;
      if (variant == 1) {
        float needles = 0.;
        for (int k = 0; k < 3; k++) {
          vec2 q = geoRotation(1.9 * float(k) + .4) * p * 1.3 + float(k) * 7.;
          vec2 cell = floor(q);
          vec2 f = fract(q) - .5;
          float angle = 3.14159 * mineralHash(cell + 2.);
          vec2 axis = vec2(cos(angle), sin(angle));
          float across = abs(dot(f, vec2(-axis.y, axis.x)));
          float along = abs(dot(f, axis));
          float present = step(.45, mineralHash(cell + 5.));
          needles = max(needles, present * (1. - smoothstep(.008, .02 + 2. * aa, across))
            * (1. - smoothstep(.3, .48, along)));
        }
        needles *= min(amount, 1.5);
        g.body = mix(g.body, vec3(.92, .66, .22), needles);
        g.fill += .75 * needles;
        g.internal = vec3(.6, .42, .12) * needles * .25;
      } else if (variant == 2) {
        float growth = abs(fract((abs(p.x) * .58 + p.y) * .9 + .1 * broad) - .5);
        float phantom = (1. - smoothstep(.02, .06 + aa, growth)) * min(amount, 1.5) * .6;
        g.body = mix(g.body, vec3(.97), phantom);
        g.fill += .3 * phantom;
        g.scatter = .3 * phantom;
      } else {
        float veils = pow(mineralRidge(p * 1.4 + flow), 9.) * amount * .5;
        g.fill += .25 * veils;
        g.scatter = .4 * veils;
      }
      break;
    }
    case GEO_ROSE_QUARTZ: {
      // Pink, milky and soft.
      ior = 1.55;
      g.body = vec3(.94, .72, .76);
      g.absorption = vec3(.2, .55, .45);
      g.fill = .5 + .15 * (broad - .5);
      g.scatter = .7;
      g.roughness = .15;
      float silk = pow(mineralRidge(p * vec2(3., 1.2) + flow), 10.);
      g.internal = vec3(1., .86, .9) * silk * .05 * structure;
      break;
    }
    case GEO_SMOKY_QUARTZ: {
      ior = 1.55;
      float zone = smoothstep(.3, .7, .5 + .5 * cos(p.y * 3.2 + 1.6 * broad));
      zone = mix(.5, zone, min(structure, 1.5));
      g.body = mix(vec3(.46, .38, .31), vec3(.26, .21, .17), zone);
      g.absorption = vec3(.85, 1.05, 1.35) * (.75 + .5 * zone);
      g.fill = .14;
      g.roughness = .04;
      break;
    }
    case GEO_SNOWFLAKE_OBSIDIAN: {
      // Black glass with pale radiating cristobalite clusters.
      ior = 1.49;
      g.body = vec3(.055, .06, .068);
      g.absorption = vec3(2.0, 1.85, 1.65);
      g.fill = .9;
      g.roughness = .1;
      GeoCell cell = geoCells(p * 1.1, .9);
      float h = mineralHash(cell.id + 2.3);
      float angle = atan(cell.offset.y, cell.offset.x);
      float arms = abs(cos(angle * (2.5 + floor(h * 3.)) + h * 6. + 2. * mineralGrain(p * 3.)));
      float radius = (.16 + .2 * h) * (.7 + .3 * arms) * (.55 + .8 * mineralFbm(p * 5. + h * 9.));
      float flake = (1. - smoothstep(radius * .55, radius + aa, cell.f1)) * step(.25, h);
      flake *= clamp(structure, 0., 1.6);
      float fibre = mineralGrain(vec2(angle * 6., cell.f1 * 30.));
      g.body = mix(g.body, vec3(.70, .71, .70) * (.75 + .25 * fibre), clamp(flake, 0., 1.));
      g.fill = mix(g.fill, 1., clamp(flake, 0., 1.));
      g.roughness = mix(.1, .75, clamp(flake, 0., 1.));
      break;
    }
    case GEO_RAINBOW_OBSIDIAN: {
      // Dark glass with thin layers of aligned nanocrystals: colour bands
      // that shift and brighten with the viewing angle.
      ior = 1.49;
      g.body = vec3(.05, .055, .065);
      g.absorption = vec3(2.0, 1.85, 1.65);
      g.fill = .6;
      g.roughness = .05;
      float layer = dot(p, vec2(.35, .94)) + .35 * broad + .15 * sin(p.x * 1.3);
      float bands = smoothstep(.45, .9, mineralGrain(vec2(layer * 4., p.x * .3)));
      float thickness = layer * 1.7 + view * .8 + .3 * fine;
      vec3 film = geoThinFilm(thickness);
      film = mix(vec3(dot(film, lightWeights)), film, 1.15);
      float angular = .45 + .55 * smoothstep(-.6, .8, view + .4 * sin(layer * 3.1));
      g.internal = clamp(film, 0., 1.) * bands * angular * .09 * structure;
      break;
    }
    case GEO_MOLDAVITE: {
      // Olive green impact glass: wrinkled, sculpted surface, bubbles and
      // uneven depth.
      ior = 1.49;
      g.body = vec3(.30, .42, .12);
      g.absorption = vec3(1.25, .38, 1.75);
      g.fill = .12;
      g.roughness = .12;
      vec2 q = p * 1.4 + flow;
      float e = .05;
      float h0 = mineralFbm(q);
      vec2 slope = vec2(mineralFbm(q + vec2(e, 0.)) - h0, mineralFbm(q + vec2(0., e)) - h0) / e;
      g.bend = slope * 7.;
      g.light = 1. + .28 * clamp(dot(slope, -key), -1.5, 1.5);
      g.gloss = .03 * pow(max(0., dot(normalize(vec3(-slope * .5, 1.)), normalize(vec3(-key, 1.)))), 30.);
      g.depth = .6 + .8 * broad;
      GeoCell bubbles = geoCells(p * 3.2, .9);
      float h = mineralHash(bubbles.id + 8.);
      float radius = .12 + .2 * h;
      float inside = (1. - smoothstep(radius - aa, radius + aa, bubbles.f1)) * step(1. - .35 * structure, h);
      float wall = smoothstep(radius * .55, radius, bubbles.f1) * inside;
      g.bend += -bubbles.offset / radius * inside * 5.;
      g.fill *= 1. - .6 * inside;
      g.body = mix(g.body, g.body * .5, wall * .6);
      g.internal = vec3(.75, .85, .6) * pow(wall, 3.) * .12
        * (.5 + .5 * dot(normalize(-bubbles.offset + vec2(.001)), key));
      break;
    }
    case GEO_TEKTITE: {
      // Dark brown-black glass with flow streaks and a pitted skin.
      ior = 1.50;
      g.body = vec3(.10, .075, .05);
      g.absorption = vec3(1.4, 1.75, 2.2);
      g.fill = .9 - .3 * smoothstep(.6, .9, broad);
      g.roughness = .35;
      float streaks = pow(.5 + .5 * sin(p.y * 6. + 4. * broad + 2. * fine), 5.);
      g.body += vec3(.06, .045, .025) * streaks * structure;
      GeoCell pits = geoCells(p * 4., .9);
      float radius = .18 + .15 * mineralHash(pits.id);
      float pit = 1. - smoothstep(radius * .5, radius, pits.f1);
      g.light = 1. - .45 * pit * min(structure, 1.5);
      break;
    }
    case GEO_LIBYAN_GLASS: {
      // Pale yellow glass, partly milky, with bubbles and dark specks.
      ior = 1.46;
      float milk = smoothstep(.45, .75, mineralFbm(p * .8 + flow));
      g.body = mix(vec3(.94, .88, .58), vec3(.97, .94, .80), milk);
      g.absorption = vec3(.04, .18, .85);
      g.fill = .1 + .55 * milk;
      g.scatter = .2 + .6 * milk;
      g.roughness = .2;
      float specks = mineralSpecks(p * 9., .08 * structure, .04);
      g.body = mix(g.body, vec3(.25, .18, .10), specks);
      g.fill = mix(g.fill, 1., specks);
      GeoCell bubbles = geoCells(p * 5., .9);
      float bubble = (1. - smoothstep(.12, .16 + aa, bubbles.f1)) * step(1. - .25 * structure, mineralHash(bubbles.id));
      g.internal = vec3(.9, .85, .7) * bubble * .08;
      break;
    }
    case GEO_PUMICE: {
      // Frothy and porous: open, stretched cavities in a pale rough matrix.
      ior = 1.50;
      g.body = vec3(.80, .78, .72) * (.92 + .16 * mineralFineGrain(local, 1.2, pixelWidth) + .1 * (broad - .5));
      g.fill = .97;
      g.roughness = 1.;
      float shade = 1.;
      for (int k = 0; k < 2; k++) {
        float s = k == 0 ? 1. : 2.3;
        GeoCell cell = geoCells(p * vec2(1.6, 3.6) * s + float(k) * 13., .85);
        float radius = (.26 + .14 * mineralHash(cell.id + 1.)) * (.6 + .4 * min(structure, 1.5));
        float hole = 1. - smoothstep(radius - aa * s, radius + aa * s, cell.f1);
        float wall = dot(normalize(cell.offset + vec2(.001)), -key);
        shade = min(shade, mix(1., .32 + .25 * wall * smoothstep(0., radius, cell.f1), hole));
      }
      g.body *= shade;
      g.light = .9 + .1 * fine;
      break;
    }
    case GEO_GRANITE: {
      // An interlocking mosaic of mineral grains. Each grain is quartz,
      // feldspar, mica or hornblende, with its own colour, translucency,
      // gloss and surface tilt, so refraction follows the grains.
      ior = 1.55;
      vec4 mix4 = variant == 2 ? vec4(.05, .25, .35, .35) : vec4(.30, .50, .12, .08);
      vec3 feldspar = variant == 1 ? vec3(.88, .62, .55) : variant == 2 ? vec3(.42, .45, .42)
        : variant == 3 ? vec3(.68, .28, .22) : vec3(.86, .84, .80);
      GeoCell grain = geoCells(p * 4.2, .95);
      GeoCell crystal = geoCells(p * 1.5 + 31., .9);
      float h = mineralHash(grain.id + 3.);
      float h2 = mineralHash(grain.id + 17.);
      vec2 tilt = vec2(mineralHash(grain.id + 29.), mineralHash(grain.id + 41.)) - .5;
      int kind = h < mix4.x ? 0 : h < mix4.x + mix4.y ? 1 : h < mix4.x + mix4.y + mix4.z ? 2 : 3;
      float boundary = grain.f2 - grain.f1;
      // Feldspar megacrysts: a coarser population of large grains.
      if (variant != 2 && mineralHash(crystal.id + 5.) < .12 * structure) {
        kind = 1;
        h2 = mineralHash(crystal.id + 17.);
        tilt = vec2(mineralHash(crystal.id + 29.), mineralHash(crystal.id + 41.)) - .5;
        boundary = (crystal.f2 - crystal.f1) * 2.8;
      }
      float texture = mineralFineGrain(local, 1.4, pixelWidth) + .6 * (mineralGrain(p * 14. + h * 40.) - .5);
      vec3 colour;
      float fill, roughness, bend, glint;
      if (kind == 0) {        // quartz: smoky, glassy, refracting
        colour = vec3(.60, .61, .63) * (.85 + .3 * h2 + .15 * texture); fill = .42; roughness = .04; bend = 9.; glint = 1.;
      } else if (kind == 1) { // feldspar: milky, with cleavage sheen
        colour = feldspar * (.9 + .2 * h2 + .1 * texture); fill = .88; roughness = .3; bend = 3.; glint = .4;
        g.internal += feldspar * .12 * pow(abs(cos(6.2831853 * h2 + view * 3.)), 14.);
      } else if (kind == 2) { // biotite mica: black, mirror-like flakes
        colour = vec3(.05, .045, .04) * (1. + .8 * texture); fill = 1.; roughness = .02; bend = 1.5; glint = 1.6;
      } else {                // hornblende: dark green-black, duller
        colour = vec3(.09, .10, .08) * (1. + .6 * texture); fill = 1.; roughness = .25; bend = 2.; glint = .5;
      }
      vec3 facet = normalize(vec3(tilt * .7, 1.));
      vec3 halfway = normalize(normalize(vec3(-key, 1.)) + vec3(0., 0., 1.));
      g.gloss = glint * .09 * pow(max(dot(facet, halfway), 0.), mix(12., 90., 1. - roughness));
      float seam = 1. - smoothstep(0., .03 + 2. * aa, boundary);
      g.body = colour * (1. - .45 * seam);
      g.fill = mix(fill, 1., seam * .7);
      g.roughness = roughness;
      g.bend = tilt * bend * (.5 + .5 * structure);
      g.absorption = kind == 0 ? vec3(.6, .6, .55) : vec3(2.);
      g.scatter = kind == 0 ? .25 : .5;
      g.light = 1. + .12 * dot(tilt, -key);
      break;
    }
    case GEO_MARBLE: {
      // A milky matrix with flowing veins at several depths. Near veins are
      // crisp; deeper veins are softer and shift with the viewing angle.
      ior = 1.58;
      vec3 matrix, vein, minor;
      if (variant == 1) { matrix = vec3(.07, .07, .075); vein = vec3(.90, .89, .86); minor = vec3(.55, .55, .55); }
      else if (variant == 2) { matrix = vec3(.08, .26, .17); vein = vec3(.82, .90, .82); minor = vec3(.03, .10, .06); }
      else if (variant == 3) { matrix = vec3(.90, .72, .70); vein = vec3(.66, .30, .30); minor = vec3(.97, .93, .90); }
      else if (variant == 4) { matrix = vec3(.95, .94, .91); vein = vec3(.78, .60, .30); minor = vec3(.62, .62, .64); }
      else { matrix = vec3(.93, .93, .91); vein = vec3(.40, .41, .45); minor = vec3(.62, .63, .66); }
      vec2 warp = geoRotation(.5) * p * vec2(.55, 1.) + 1.6 * vec2(mineralFbm(p * .7), mineralFbm(p * .7 + 5.2));
      if (variant == 5) {
        // Breccia: broken clasts of several colours in a veined cement.
        GeoCell clast = geoCells(warp * 1.2, .9);
        float h = mineralHash(clast.id + 7.);
        matrix = h < .3 ? vec3(.86, .76, .62) : h < .55 ? vec3(.62, .30, .22) : h < .8 ? vec3(.93, .91, .87) : vec3(.42, .40, .36);
        float cement = 1. - smoothstep(.02, .09 + aa, clast.f2 - clast.f1);
        vein = vec3(.30, .26, .22);
        matrix = mix(matrix, vein, cement * min(structure, 1.5) * .67);
      }
      float mottle = mineralFbm(p * 1.3 + 3.);
      matrix *= .93 + .14 * mottle;
      float width = mix(30., 10., min(structure, 2.) * .5);
      float near = pow(1. - abs(2. * mineralFbm(warp * .8) - 1.), width);
      float fineVeins = pow(1. - abs(2. * mineralFbm(warp * 2.1 + 3.) - 1.), width * 1.6) * .7;
      vec2 parallax = vec2(view * .22, view * .08);
      float deep = pow(1. - abs(2. * mineralFbm((warp + parallax) * .65 + 9.) - 1.), width * .45) * .55;
      float veins = clamp(near * structure, 0., 1.);
      vec3 body = mix(matrix, minor, clamp(deep * structure, 0., 1.) * .55);
      body = mix(body, minor, clamp(fineVeins * structure, 0., 1.));
      g.body = mix(body, vein, veins);
      // Denser vein material bends light differently from the matrix.
      float e = .04;
      float v0 = mineralFbm(warp * .8);
      vec2 gradient = vec2(mineralFbm((warp + vec2(e, 0.)) * .8) - v0, mineralFbm((warp + vec2(0., e)) * .8) - v0) / e;
      g.bend = gradient * 3. * (veins + .3);
      g.fill = .72 + .18 * veins;
      g.scatter = .65;
      g.absorption = (vec3(1.) - matrix) * 2. + .3;
      g.depth = 1.2 - .4 * deep;
      g.roughness = .06 + .22 * mineralGrain(p * .9 + 21.);
      break;
    }
    case GEO_BASALT: {
      ior = 1.60;
      g.body = vec3(.17, .17, .18) * (.9 + .25 * mineralFineGrain(local, 1.1, pixelWidth) + .1 * broad);
      g.fill = 1.;
      g.roughness = .5;
      vec2 q = p * 7.;
      vec2 cell = floor(q);
      vec2 jitter = (vec2(mineralHash(cell + 21.), mineralHash(cell + 37.)) - .5) * .5;
      vec2 f = geoRotation(6.2831853 * mineralHash(cell + 3.)) * (fract(q) - .5 - jitter);
      float lath = (1. - smoothstep(.04, .07 + aa * 7., abs(f.y))) * (1. - smoothstep(.22, .3, abs(f.x)))
        * step(.6, mineralHash(cell + 9.));
      g.body = mix(g.body, vec3(.55, .56, .54), lath * min(structure, 1.5) * .67);
      GeoCell vesicles = geoCells(p * 3., .9);
      float hole = (1. - smoothstep(.12, .15 + aa * 3., vesicles.f1)) * step(1. - .2 * structure, mineralHash(vesicles.id));
      g.light = 1. - .6 * hole;
      break;
    }
    case GEO_SLATE: {
      ior = 1.58;
      vec3 tone = variant == 1 ? vec3(.22, .28, .22) : variant == 2 ? vec3(.30, .18, .20)
        : variant == 3 ? vec3(.10, .10, .11) : vec3(.22, .24, .27);
      vec2 axis = vec2(.97, .25);
      float u = dot(p, vec2(-axis.y, axis.x)) * 9. + .4 * broad;
      float layer = mineralGrain(vec2(u, dot(p, axis) * .2));
      g.body = tone * (.82 + .3 * layer * min(structure, 1.5) + .08 * mineralFineGrain(local, 1., pixelWidth));
      g.fill = 1.;
      g.roughness = .45;
      g.gloss = .015 * pow(.5 + .5 * cos(u * 2. + view * 4.), 8.);
      g.light = .95 + .1 * layer;
      break;
    }
    case GEO_SANDSTONE: {
      ior = 1.55;
      vec3 a = variant == 1 ? vec3(.62, .32, .22) : vec3(.86, .74, .55);
      vec3 b = variant == 1 ? vec3(.48, .22, .15) : vec3(.76, .60, .42);
      float u = p.y + .4 * sin(p.x * .7 + 2. * broad) + .15 * fine;
      float beds = fract(u * 2.2);
      vec3 colour = mix(a, b, smoothstep(.3, .9, beds) * min(structure, 1.5) * .67);
      if (variant == 2) {
        float bands = .5 + .5 * cos(u * 5. + 2. * broad);
        colour = mix(vec3(.90, .66, .44), vec3(.62, .30, .26), smoothstep(.4, .8, bands) * min(structure, 1.5) * .67);
      }
      g.body = colour * (.9 + .35 * mineralFineGrain(local, 1.3, pixelWidth));
      g.fill = 1.;
      g.roughness = .9;
      break;
    }
    case GEO_TRAVERTINE: {
      ior = 1.60;
      float u = p.y * 2. + .3 * sin(p.x * .9 + broad * 2.);
      float layer = .5 + .5 * cos(u * 6.2831853 * .8 + 2. * fine);
      g.body = mix(vec3(.86, .79, .66), vec3(.78, .68, .54), layer * .6) * (.95 + .1 * mineralFineGrain(local, 1.3, pixelWidth));
      GeoCell voids = geoCells(vec2(p.x * 1.2, u * 1.6), .9);
      float radius = .3 * (.4 + .6 * mineralHash(voids.id)) * min(structure, 1.5);
      float hole = (1. - smoothstep(radius * .6, radius + aa, length(voids.offset * vec2(.35, 1.))))
        * step(.35, mineralHash(voids.id + 4.));
      g.body = mix(g.body, vec3(.45, .38, .28), hole * (1. - .7 * polish));
      g.fill = 1.;
      g.roughness = .45;
      break;
    }
    case GEO_ONYX: {
      ior = 1.55;
      float u = dot(p, vec2(.2, .98)) + .25 * broad + .08 * fine;
      float bands = .5 + .5 * cos(u * 9. + 3. * mineralGrain(vec2(u * 3., 0.)));
      bands = mix(.5, bands, min(structure, 1.5) * .67 + .33);
      if (variant == 1) {
        g.body = mix(vec3(.75, .45, .15), vec3(.96, .82, .55), bands);
        g.absorption = vec3(.1, .5, 1.4);
        g.fill = .32 + .25 * (1. - bands);
        g.scatter = .6;
      } else if (variant == 2) {
        g.body = mix(vec3(.45, .70, .40), vec3(.90, .93, .86), smoothstep(.6, .9, bands));
        g.absorption = vec3(1.1, .3, 1.0);
        g.fill = .4 + .3 * bands;
        g.scatter = .5;
      } else {
        float white = smoothstep(.65, .9, bands);
        g.body = mix(vec3(.04, .04, .045), vec3(.92, .91, .89), white);
        g.absorption = vec3(2.);
        g.fill = mix(.92, .8, white);
        g.scatter = .3;
      }
      g.roughness = .06;
      break;
    }
    case GEO_MALACHITE: {
      // Concentric green bands around several growth centres, with a silky
      // sheen that moves along the bands.
      ior = 1.80;
      GeoCell centre = geoCells(p * .45, .9);
      float r = centre.f1 * 2.2 + .08 * mineralGrain(p * 2.);
      float bands = .5 + .5 * cos(r * 34. + 3. * mineralGrain(p * 1.5));
      bands = pow(bands, mix(1., 2.5, min(structure, 1.5) * .67));
      vec3 dark = vec3(.02, .22, .12), mid = vec3(.08, .50, .30), light = vec3(.35, .80, .55);
      g.body = bands < .5 ? mix(dark, mid, bands * 2.) : mix(mid, light, bands * 2. - 1.);
      g.body = mix(g.body, dark, (1. - smoothstep(0., .05 + aa, centre.f2 - centre.f1)) * .6);
      g.gloss = .035 * pow(.5 + .5 * cos(r * 34. + view * 6.), 10.);
      g.fill = 1.;
      g.roughness = .15;
      break;
    }
    case GEO_LAPIS: {
      // Ultramarine with white calcite streaks and golden pyrite specks.
      ior = 1.50;
      float mottle = mineralFbm(p * 1.4);
      g.body = mix(vec3(.06, .12, .48), vec3(.18, .28, .72), mottle);
      float calcite = pow(mineralRidge(p * vec2(.8, 1.6) + 4.), 12.) * structure;
      g.body = mix(g.body, vec3(.85, .86, .88), clamp(calcite, 0., 1.));
      vec2 q = p * 11.;
      float pyrite = mineralSpecks(q, .1 * structure, .05);
      float sparkle = pow(.5 + .5 * cos(6.2831853 * mineralHash(floor(q) + 2.) + view * 4.), 6.);
      g.body = mix(g.body, vec3(.85, .70, .32), pyrite);
      g.internal = vec3(.95, .78, .35) * pyrite * sparkle * .5;
      g.fill = 1.;
      g.roughness = .2;
      break;
    }
    case GEO_TIGER_EYE: {
      // Fibrous bands whose chatoyant light rolls across as the angle
      // changes; neighbouring bands carry the fibres the other way.
      ior = 1.54;
      vec3 low = variant == 1 ? vec3(.10, .15, .22) : variant == 2 ? vec3(.30, .08, .05) : vec3(.35, .20, .06);
      vec3 high = variant == 1 ? vec3(.40, .55, .70) : variant == 2 ? vec3(.75, .30, .18) : vec3(.82, .56, .20);
      float u = p.x * 1.4 + .6 * sin(p.y * .9 + broad * 2.);
      float band = floor(u * 1.1);
      float h = mineralHash(vec2(band, 3.));
      float direction = h > .5 ? 1. : -1.;
      float chatoyance = pow(max(0., cos((fract(u * 1.1) - .5) * 3. + direction * view * 2.5 + h * 2.)), 8.);
      float fibres = mineralGrain(vec2(u * 40., p.y * .8));
      g.body = mix(low, high, chatoyance * min(structure, 1.5) * .67 + .2 * fibres);
      g.internal = high * chatoyance * .18;
      g.fill = 1.;
      g.roughness = .1;
      break;
    }
    case GEO_JASPER: {
      ior = 1.54;
      if (variant == 1) {
        // Picture jasper: landscape-like layers with dark dendrites.
        float u = p.y + .5 * mineralFbm(p * .5);
        float layers = .5 + .5 * cos(u * 7.);
        g.body = mix(vec3(.70, .55, .38), vec3(.45, .32, .22), layers);
        g.body *= 1. - .5 * pow(mineralRidge(p * 3.), 14.) * structure;
      } else if (variant == 2) {
        // Ocean jasper: orbs with concentric rings.
        GeoCell orb = geoCells(p * 1.6, .9);
        float radius = .3 + .12 * mineralHash(orb.id);
        float inside = 1. - smoothstep(radius - aa, radius + aa, orb.f1);
        float rings = .5 + .5 * cos(orb.f1 * 60.);
        vec3 orbColour = mix(vec3(.30, .52, .38), vec3(.92, .90, .82), rings);
        g.body = mix(vec3(.62, .66, .52) * (.9 + .2 * broad), orbColour, inside * min(structure, 1.5) * .67);
      } else {
        float mottle = mineralFbm(p * 1.2);
        g.body = mix(vec3(.55, .14, .10), vec3(.35, .08, .06), smoothstep(.4, .7, mottle));
        g.body = mix(g.body, vec3(.82, .72, .66), pow(mineralRidge(p * 1.7 + 6.), 16.) * structure * .5);
      }
      g.fill = 1.;
      g.roughness = .3;
      break;
    }
    case GEO_GEODE: {
      // A rind, agate bands and a crystal-lined cavity, centred on the surface.
      ior = 1.55;
      vec2 q = (local - size * .5) / max(size * .5, vec2(1.));
      float angle = atan(q.y, q.x);
      float r = length(q) + .06 * mineralGrain(vec2(angle * 3., 1.)) + .03 * fine;
      float cavity = variant == 2 ? 0. : .58;
      float rind = smoothstep(.86, .92, r);
      float bands = .5 + .5 * cos(r * 70. + 2. * mineralGrain(vec2(angle * 8., r * 4.)));
      vec3 agate = variant == 1 ? mix(vec3(.55, .48, .62), vec3(.92, .90, .94), bands)
        : mix(vec3(.55, .62, .70), vec3(.93, .93, .92), bands);
      vec3 body = mix(agate, vec3(.42, .36, .30) * (.8 + .3 * fine), rind);
      float fill = mix(.55, 1., rind);
      if (r < cavity) {
        GeoCell crystal = geoCells(local / (scale * .32), .9);
        float facing = dot(normalize(crystal.offset + vec2(.001)), -key);
        float tip = 1. - smoothstep(0., .5, crystal.f1);
        vec3 tone = variant == 1 ? vec3(.55, .30, .70) : vec3(.90, .91, .93);
        body = tone * (.55 + .35 * facing + .25 * tip);
        fill = .55;
        g.gloss = .12 * pow(max(0., facing), 12.) * tip * structure;
        g.light = .45 + .55 * smoothstep(0., cavity, r);
      }
      g.body = body;
      g.fill = fill;
      g.scatter = .5;
      g.absorption = vec3(1.2);
      g.roughness = mix(.1, .8, rind);
      break;
    }
    case GEO_PYRITE: {
      // Brassy metallic cubes of many sizes, grown through each other, with
      // striated faces; a dark matrix shows between them.
      ior = 2.;
      g.body = vec3(.16, .14, .11) * (.9 + .3 * fine);
      g.metal = 0.;
      for (int k = 0; k < 2; k++) {
        float density = k == 0 ? 1.1 : 2.3;
        vec2 q = geoRotation(.3 + 1.1 * float(k)) * p * density + float(k) * 17.;
        GeoCell cell = geoCells(q, .8);
        float h = mineralHash(cell.id + 1.);
        if (h < .25) continue;
        vec2 f = geoRotation(.5 * (mineralHash(cell.id + 4.) - .5)) * -cell.offset;
        float half_ = .22 + .2 * h;
        float cube = 1. - smoothstep(half_ - aa * density, half_ + aa * density, max(abs(f.x), abs(f.y)));
        if (cube <= 0.) continue;
        vec2 axis = mineralHash(cell.id + 9.) > .5 ? vec2(1., 0.) : vec2(0., 1.);
        float striae = .5 + .5 * cos(dot(f, axis) * 120.);
        vec2 tilt = (vec2(mineralHash(cell.id + 7.), mineralHash(cell.id + 13.)) - .5) * .6;
        float facing = dot(normalize(vec3(tilt, 1.)), normalize(vec3(-key, .8)));
        vec3 brass = vec3(.82, .70, .38) * (.78 + .12 * striae * structure + .3 * facing);
        g.body = mix(g.body, brass, cube);
        g.metal = max(g.metal, cube);
        g.bend = mix(g.bend, tilt * 20., cube);
        g.gloss = mix(g.gloss, .08 * pow(max(0., facing), 20.), cube);
      }
      g.fill = 1.;
      g.roughness = .1;
      break;
    }
    case GEO_BISMUTH: {
      // Stepped hopper crystals with an oxide film in interference colours.
      ior = 2.;
      vec2 q = p * .9;
      vec2 cell = floor(q);
      vec2 f = geoRotation(1.5708 * mineralHash(cell + 3.)) * (fract(q) - .5);
      float r = max(abs(f.x), abs(f.y));
      float steps = 4. * (.6 + .4 * min(structure, 1.5));
      float terrace = floor(r * steps * 2.);
      float riser = 1. - smoothstep(.0, .12, fract(r * steps * 2.));
      float present = 1. - smoothstep(.46, .5, r);
      float thickness = .3 + terrace * .21 + mineralHash(cell + 9.) * .5 + .15 * mineralGrain(p * 3.);
      vec3 film = geoThinFilm(thickness);
      film = clamp(mix(vec3(dot(film, lightWeights)), film, 1.05), 0., 1.);
      vec2 outward = r > 0. ? (abs(f.x) > abs(f.y) ? vec2(sign(f.x), 0.) : vec2(0., sign(f.y))) : vec2(0.);
      g.body = mix(vec3(.15, .15, .17), film * .7 + .18, present) * (1. - .35 * riser * present);
      g.metal = present;
      g.bend = outward * riser * 6. * present;
      g.light = 1. + .25 * riser * dot(outward, -key);
      g.fill = 1.;
      g.roughness = .06;
      break;
    }
  }

  // Conchoidal fracture: shell-shaped ripple fronts that curve the surface.
  if (fracture > 0.) {
    vec2 shellBend;
    vec2 shell = mineralConchoidal(p, fracture, shellBend);
    g.bend += shellBend;
    g.light *= shell.x;
    g.gloss += shell.y;
  }

  // Polish and translucency adjust the material's own defaults around .5.
  g.roughness = clamp(g.roughness + (.5 - polish) * .8, 0., 1.);
  if (translucency < .5) g.fill = mix(g.fill, 1., (.5 - translucency) * 2.);
  else g.fill *= 1. - (translucency - .5) * 1.2;
  g.fill = clamp(g.fill, 0., 1.);

  float incidence = 1.44 * refractionBand * (.75 + .25 * refractionBand);
  float refractedAngle = asin(sin(incidence) / ior);
  vec2 offset = normal * tan(incidence - refractedAngle) * (16. + 8. * depth) + flow * 5.;
  vec2 displaced = screen + max(0., refraction) * (offset + g.bend);
  vec2 overhang = max(-displaced, displaced - backdropSize);
  vec2 lookup = mix(displaced, screen, smoothstep(0., 8., max(overhang.x, overhang.y)));
  vec2 uv = lookup / backdropSize;
  vec3 direct = max(lgOpticalDecode(lgSplitOpticalBackdrop(lgOpticalBackdrop(uv), uv, chromaticOffset)), 0.);
  vec3 rear = direct;
  float diffusion = g.scatter + .4 * g.roughness * (1. - g.fill);
  if (diffusion > .01) {
    vec2 spread = vec2(4.2, 2.8) * depth * (1. + 1.5 * g.scatter);
    vec3 diffuse = .5 * (mineralLinearSample(lookup + spread, backdropSize)
      + mineralLinearSample(lookup - spread, backdropSize));
    rear = mix(direct, diffuse, clamp(diffusion, 0., 1.));
  }

  float illumination = dot(rear, lightWeights);
  vec3 color = g.body * g.body * g.light * (g.fill + .19 * illumination) + g.gloss
    + rear * exp(-g.absorption * depth * g.depth) * (1. - g.fill);
  color += g.internal * (.61 + .39 * illumination);
  if (g.metal > 0.) {
    // Metals reflect their surroundings in their own colour.
    vec3 surroundings = mineralLinearSample(screen + g.bend * 2. - normal * 12. * edge, backdropSize);
    float envLight = dot(surroundings, lightWeights);
    vec3 metallic = g.body * g.body * (.35 + .9 * envLight) + surroundings * g.body * .35;
    color = mix(color, metallic * g.light + g.gloss, g.metal);
  }
  float f0 = (ior - 1.) / (ior + 1.);
  float fresnel = mix(f0 * f0, 1., pow(1. - cos(incidence), 5.));
  float keyLight = max(0., dot(normal, key));
  vec3 sheen = mix(vec3(1.), g.body, .35 + .5 * g.metal);
  color += sheen * (.22 + .78 * keyLight * keyLight) * (1. - .8 * g.roughness)
    * (.35 * fresnel * edge + (.34 + .50 * fresnel) * rim);

  // Keep the surface readable under the panel's text, as MineralGL does.
  int lightness = geoLightness(profile, variant);
  if (lightness < 0) lightness = opticalLightInk ? 0 : 1;
  float lum = max(dot(color, lightWeights), .0001);
  if (lightness == 1) {
    float floorLight = .30;
    color += max(0., floorLight - lum);
  } else {
    float ceiling = .155 + .31 * rim;
    color *= min(1., ceiling / lum);
  }
  return clamp(color, 0., 1.);
}
