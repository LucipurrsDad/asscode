// SPDX-License-Identifier: AGPL-3.0-or-later
// Portable core shared with FabGUI (static/mineralGL/slime.glsl). Keep the two copies identical below this header.
// SlimeGL — Living Ectoplasm. Local coordinates use logical pixels with +Y
// downward. No textures, frame state, or renderer-specific uniforms in the
// material math: the host supplies clocks and composites the resulting lens.

float slimeHash(vec2 p) {
  vec3 q = fract(vec3(p.xyx) * vec3(.1031, .1030, .0973));
  q += dot(q, q.yzx + 33.33);
  return fract((q.x + q.y) * q.z);
}

float slimeNoise(vec2 p) {
  vec2 cell = floor(p);
  vec2 f = fract(p);
  f = f * f * (3. - 2. * f);
  return mix(mix(slimeHash(cell), slimeHash(cell + vec2(1., 0.)), f.x),
    mix(slimeHash(cell + vec2(0., 1.)), slimeHash(cell + 1.), f.x), f.y);
}

struct SlimeInclusion {
  vec3 light;
  float shade;
  vec2 bend;
};

SlimeInclusion slimeDrip(vec2 local, vec2 size, float time, float density, float viscosity, float aa, float offsetSeed) {
  SlimeInclusion layer = SlimeInclusion(vec3(0.), 0., vec2(0.));
  float pitch = clamp(size.x / 4.5, 64., 132.);
  float lane = floor(local.x / pitch);
  float seed = slimeHash(vec2(lane, 17. + offsetSeed));
  if (seed > density * .88) return layer;
  float cycle = (time * mix(1.24, .72, viscosity)) / mix(6.8, 15.6, seed) + slimeHash(vec2(lane, 78.));
  vec2 id = vec2(lane + offsetSeed, floor(cycle));
  float variant = slimeHash(id + 42.);
  float age = fract(cycle);
  float stretch = smoothstep(.12, .85, age);
  float life = smoothstep(0., .18, age) * (1. - smoothstep(.69, 1., age));
  float reach = min(size.y * .89, pitch * 1.65) * mix(.48, 1., variant);
  float tip = reach * (.10 + .90 * stretch * stretch);
  float width = mix(3.2, 8.7, variant) * (1. + .32 * viscosity) * mix(.68, 1., density);
  float x = (lane + mix(.27, .73, slimeHash(id + 8.3))) * pitch;
  x += sin(local.y * .026 - time * .68 + seed * 8.) * width * .35;
  if (local.y > tip + width * 1.5 || abs(local.x - x) > width * 2.35) return layer;

  vec2 offset = vec2(local.x - x, local.y - tip);
  float neck = width * mix(.68, .27, stretch);
  float strand = length(vec2(offset.x, max(offset.y, 0.))) - neck;
  float bulb = length(offset * vec2(1., .84)) - width * mix(.63, 1.15, stretch);
  float join = max(width * .64 - abs(strand - bulb), 0.) / (width * .64);
  float distance = min(strand, bulb) - join * join * width * .16;
  if (variant > .65 && age > .25 && age < .70) {
    float merge = smoothstep(.28, .65, age);
    float side = seed > .5 ? 1. : -1.;
    vec2 pocket = offset - vec2(side * width * mix(1.76, .38, merge), -width * mix(2.4, .2, merge));
    float lobe = length(pocket) - width * .55 * smoothstep(.25, .36, age);
    float bond = max(.60 - abs(distance - lobe) / width, 0.);
    distance = min(distance, lobe) - bond * bond * width * .42;
  }
  float fill = (1. - smoothstep(-aa, aa, distance)) * life;
  float rim = (1. - smoothstep(aa, aa + 2.4, abs(distance + 1.))) * fill;
  float facing = smoothstep(.14, .8, -offset.x / width);
  float seam = fill * exp(-abs(offset.x + neck * .52) / (aa + 1.2));
  layer.light = fill * vec3(.03, .092, .016) + (seam * .19 + rim * facing * .47) * vec3(.84, 1., .42);
  layer.shade = fill * .27 + rim * (1. - facing) * .21;
  layer.bend = fill * clamp(offset / width, -1., 1.) * 2.6;
  return layer;
}

// As in AmberGL, depth layers have separate stable cells and treat the bright
// rim, transmitted light and lens offset independently. Each bubble lives
// within its cell and eases out before its seed or starting position changes.
SlimeInclusion slimeBubble(vec2 local, float time, float density, float size, float spread,
                           float viscosity, float aa, bool deep) {
  SlimeInclusion layer = SlimeInclusion(vec3(0.), 0., vec2(0.));
  float pitch = deep ? 71. : 106.;
  vec2 grid = (local + (deep ? vec2(36., 49.) : vec2(0., 19.))) / pitch;
  vec2 cell = floor(grid);
  vec2 id = cell + (deep ? vec2(19., 11.) : vec2(7., 3.));
  if (slimeHash(id) > density * (deep ? .76 : .69)) return layer;
  float seed = slimeHash(id + 51.);
  float phase = slimeHash(id + 9.1);
  float diameterSeed = mix(.55, 1.63, seed);
  float bubbleSize = (deep ? 4.3 : 7.0) * size * mix(1., diameterSeed, spread);
  float speed = mix(.077, .168, seed) * mix(1.30, .72, viscosity);
  speed *= mix(.86, 1.14, slimeHash(id + 23.));
  float cycle = time * speed + phase;
  float age = fract(cycle);
  float life = smoothstep(0., .16, age) * (1. - smoothstep(.79, 1., age));
  bool trapped = slimeHash(id + 3.6) < viscosity * .32;
  float rise = trapped ? mix(age * .29, age, smoothstep(.58, .95, age)) : age;
  float margin = min(.32, (bubbleSize * 1.56 + 2.) / pitch);
  float drift = sin(time * mix(.54, 1.1, seed) + phase * 19.) * .068;
  float horizontalMargin = max(.27, margin + .07);
  float center = mix(horizontalMargin, 1. - horizontalMargin, slimeHash(id + vec2(floor(cycle), 13.))) + drift;
  vec2 delta = (fract(grid) - vec2(center, mix(1. - margin, margin, rise))) * pitch;
  if (max(abs(delta.x), abs(delta.y)) > bubbleSize * 1.72 + aa) return layer;

  float breath = mix(.78, 1.08, smoothstep(0., .55, age)) + .075 * sin(time * 1.3 + seed * 12.);
  vec2 p = delta / (bubbleSize * breath) * vec2(1., mix(.85, 1.23, phase));
  float r = length(p);
  // A small nearby pocket can join the main bubble as it rises.
  if (seed > .72 && age < .60) {
    vec2 satellite = p - vec2(mix(1.30, .38, smoothstep(.20, .60, age)), -.27);
    float lobe = length(satellite) + mix(.47, .95, smoothstep(.23, .60, age));
    float blend = max(.23 - abs(r - lobe), 0.) / .23;
    r = min(r, lobe) - blend * blend * .0575;
  }
  float soft = aa / bubbleSize + (deep ? .09 : .035);
  float facing = smoothstep(-.72, .86, dot(p, vec2(-.58, -.81)));
  float rim = 1. - smoothstep(.018, .17 + soft, abs(r - .93));
  float core = 1. - smoothstep(.67, 1. + soft, r);
  float glint = 1. - smoothstep(.06, .29 + soft, length(p + vec2(.36, .52)));
  float pop = 0.;
  if (phase > .76) {
    float outburst = smoothstep(.85, .965, age);
    pop = (1. - smoothstep(.018, .095 + soft, abs(r - 1. - outburst * .30)))
      * outburst * (1. - outburst);
    life *= 1. - smoothstep(.85, .90, age);
  }
  float depth = deep ? .48 : 1.;
  layer.light = depth * (life * (rim * facing * .53 + glint * .68) + pop * .52) * vec3(.74, .96, .49);
  layer.shade = life * depth * (core * .19 + rim * (1. - facing) * .30);
  layer.bend = -delta * core * life * depth * .33;
  return layer;
}

struct SlimeSurface {
  vec3 gel;
  vec2 bend;
  float opacity;
};

SlimeSurface shadeSlime(vec2 local, vec2 size, vec2 normal, float distance, float aa, float seed,
                       vec2 time, vec4 optics, vec4 layers, float glow) {
  // Two domain warps on different paths, with opposite shearing directions.
  // Neither the color nor the shiny folds translate as a single texture.
  vec2 domain = vec2(slimeHash(vec2(seed, 47.)), slimeHash(vec2(seed, 81.)));
  vec2 base = local / mix(64., 114., optics.w) + domain * 56.;
  float flow = time.y;
  vec2 warps = vec2(
    slimeNoise(base * .64 + vec2(sin(flow * .43), cos(flow * .29)) * .85),
    slimeNoise(base * .83 + vec2(8. + cos(flow * .31), 12. - sin(flow * .51)) * .91)) - .5;
  vec2 current = base + optics.z * 2.55 * vec2(warps.y, -warps.x);
  current.y += warps.x * mix(.27, .82, optics.w);
  float body = slimeNoise(current);
  float filament = slimeNoise(current * vec2(1.77, 1.44) - warps * 1.2
    + vec2(sin(flow * .68), cos(flow * .37)) * .69);
  float matrix = mix(body, filament, mix(.37, .19, optics.w));
  float edge = 1. - smoothstep(0., min(15., size.y * .34), -distance);
  float litRim = edge * edge * (.17 + .83 * max(0., dot(normal, vec2(-.48, -.87))));
  float ribbon = 1. - smoothstep(.015, .115, abs(matrix - .63));
  float acid = smoothstep(.51, .88, matrix);
  float wet = ribbon * smoothstep(.52, .86, filament) * (.11 + .24 * glow);

  vec3 gel = mix(vec3(.014, .14, .036), vec3(.17, .53, .062), smoothstep(.13, .70, matrix));
  gel = mix(gel, vec3(.77, .89, .12), acid * (.30 + .53 * glow));
  gel += vec3(.74, 1., .48) * wet + vec3(.55, .85, .31) * litRim * .28;
  gel *= 1. - edge * .29;

  vec2 bend = normal * edge * 4.5 + warps * (5. + optics.z * 9.);
  if (layers.x > 0.) {
    SlimeInclusion drip = slimeDrip(local, size, time.x, layers.x, optics.w, aa, seed);
    gel = gel * (1. - drip.shade) + drip.light;
    bend += drip.bend;
  }
  if (layers.y > 0.) {
    vec2 bubbleLocal = local + domain * 340.;
    SlimeInclusion deep = slimeBubble(bubbleLocal, time.x, layers.y, layers.z, layers.w, optics.w, aa, true);
    SlimeInclusion near = slimeBubble(bubbleLocal, time.x, layers.y, layers.z, layers.w, optics.w, aa, false);
    gel = (gel * (1. - deep.shade) + deep.light) * (1. - near.shade) + near.light;
    bend += deep.bend + near.bend;
  }
  return SlimeSurface(gel, bend * optics.y, 1. - optics.x * mix(.91, .67, matrix));
}

vec4 slimeEye(vec2 local, vec2 center, float radius, vec4 pose, vec2 shape, float aa) {
  vec2 p = (local - center) / (radius * vec2(1., shape.y));
  if (max(abs(p.x), abs(p.y)) > 1.24) return vec4(0.);
  p.x += .10 * p.y;
  float r = length(p);
  float soft = aa / radius;
  float outline = 1. - smoothstep(1.02, 1.18 + soft, r);
  float sphere = 1. - smoothstep(.95, 1. + soft, r);
  float lid = 1. - smoothstep(shape.x * .89, shape.x * .89 + soft + .03,
    abs(p.y + (1. - shape.x) * .18) + .15 * p.x * p.x * (1. - shape.x));
  float z = sqrt(max(0., 1. - dot(p, p)));
  float diffuse = clamp(dot(vec3(p, z), vec3(-.36, -.43, .83)), 0., 1.);
  vec3 sclera = mix(vec3(.28, .50, .21), vec3(1., .99, .84), diffuse);
  vec2 iris = (p - pose.zw * .44) * vec2(1.05, 1.);
  float irisR = length(iris);
  vec3 irisColor = mix(vec3(.50, .57, .16), vec3(.10, .26, .09), smoothstep(.26, .45, irisR));
  sclera = mix(sclera, irisColor, 1. - smoothstep(.43, .45 + soft, irisR));
  sclera = mix(sclera, vec3(.018, .03, .012), 1. - smoothstep(.245, .265 + soft, irisR));
  float spark = 1. - smoothstep(.062, .098 + soft, length(iris + vec2(.105, .13)));
  float bounce = 1. - smoothstep(.030, .057 + soft, length(iris - vec2(.15, .11)));
  sclera += spark * vec3(.94, 1., .87) + bounce * vec3(.43, .59, .24);

  vec3 eyeball = mix(vec3(.056, .23, .032) * (.64 + .40 * diffuse), sclera, sphere * lid);
  return vec4(eyeball, outline * mix(.54, 1., sphere * lid));
}
