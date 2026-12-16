// SPDX-License-Identifier: GPL-3.0-only
// Adapted from LucipurrsDad/OpalGL, shaders/opal.glsl (66bd5c0).
// Coordinates are logical pixels; the host supplies the compositor's SDF.
struct OpalMaterial {
  vec4 tintAndNight; // artist tint multiplier (RGB), day/night interpolation
  vec4 optics;      // substrate density, IOR, refraction, scattering
  vec4 mineral;     // optical depth, spectral intensity, scale (px), complexity
  vec4 surface;     // internal parallax, reflectivity, edge width (px), highlight
};

float mineralNoise(vec2 p) {
  vec2 cell = floor(p);
  vec2 f = fract(p);
  // Four lattice gradients and cubic interpolation, packed by corner.
  vec4 x = mod(cell.x + vec4(0., 1., 0., 1.), 289.);
  vec4 y = mod(cell.y + vec4(0., 0., 1., 1.), 289.);
  vec4 hash = mod((34. * x + 10.) * x + y, 289.);
  hash = mod((34. * hash + 10.) * hash, 289.);
  vec4 gx = mix(vec4(-1.), vec4(1.), step(vec4(.5), fract(hash / 7.)));
  vec4 gy = mix(vec4(-1.), vec4(1.), step(vec4(.5), fract(hash / 17.)));
  vec4 n = gx * (f.x - vec4(0., 1., 0., 1.)) + gy * (f.y - vec4(0., 0., 1., 1.));
  vec2 blend = f * f * (3. - 2. * f);
  return clamp(.5 + .5 * mix(mix(n.x, n.y, blend.x), mix(n.z, n.w, blend.x), blend.y), 0., 1.);
}

vec3 spectralBands(float wavelength) {
  // Overlapping bands in linear RGB: violet, electric blue, cyan, emerald, amber.
  float violet = 1. - smoothstep(.06, .24, wavelength);
  float amber = smoothstep(.68, .91, wavelength);
  float green = smoothstep(.24, .53, wavelength) * (1. - .60 * smoothstep(.72, 1., wavelength));
  float blue = 1. - smoothstep(.35, .69, wavelength);
  return vec3(.55 * violet + amber, .86 * green, blue + .06 * amber);
}

vec3 mineralPocket(vec2 position, float footprint, float formation, float angle,
                   float night, float illumination, float backdropLight, vec4 flecks, vec4 gemstone) {
  // Jitter each pocket's center, proportions and hue. Its silhouette stays
  // inside the cell; staggering the layers hides the underlying lattice.
  vec2 cell = mod(floor(position), 289.);
  vec3 seed = fract(cell.xyx * vec3(.1031, .1030, .0973));
  seed += dot(seed, seed.yxz + 33.33);
  seed = fract((seed.xxy + seed.yzz) * seed.zyx);
  vec2 offset = fract(position) - .5 - (seed.xy - .5) * .17;
  offset.x += offset.y * (.32 * seed.z - .16);
  vec2 facet = abs(offset * mix(vec2(.86), vec2(1.37), seed.yx));
  float distanceToCore = max(facet.x, .55 * facet.x + .89 * facet.y);

  float reach = mix(.15, .28, seed.x) * gemGrainSize(seed.y, gemstone);
  float body = 1. - smoothstep(.41 * reach, reach, distanceToCore);
  float core = 1. - smoothstep(.12 * reach, .49 * reach, distanceToCore);
  float bodyLight = smoothstep(.32, .73, formation) * mix(.47, .78, illumination);
  float coreLight = smoothstep(.53, .79, formation + .23 * (seed.y - .5))
    * mix(.49, .84, night) * (1. - .30 * illumination);

  float hue = mix(.04 + .70 * seed.z, .04 + .63 * seed.z, night) + angle * gemstone.z;
  hue = mix(hue, .94, smoothstep(.91, .98, seed.z));
  // Let the fine layers fade out when they no longer resolve on the display.
  float detail = (1. - smoothstep(.20, .58, footprint)) *
    smoothstep(0., .075, .5 - max(abs(fract(position.x) - .5), abs(fract(position.y) - .5)));
  float coverage = body * bodyLight + core * coreLight;
  vec3 color = lgFleckColor(spectralBands(hue), position, offset, 2. * reach,
    seed.z, coverage * detail, backdropLight, flecks, false);
  return color * coverage * detail;
}

vec3 linearBackdrop(vec2 position, vec2 size) {
  return lgOpticalBackdropLinear(clamp(position / size, vec2(0.), vec2(1.)));
}

vec3 shadeOpal(vec2 local, float distanceToEdge, vec2 normal, float pixelWidth,
               vec2 screen, vec2 backdropSize, OpalMaterial material,
               float refractionBand, float bezel, vec2 chromaticOffset, vec4 flecks, vec4 gemstone) {
  float bevel = material.surface.z;
  float edge = bevel > 0. ? 1. - smoothstep(0., bevel, -distanceToEdge) : 0.;
  float rim = edge * edge;
  float night = material.tintAndNight.w;

  // Use the larger gradient fields for refraction and density. Their
  // variations also change which of the smaller pockets catch the light.
  float scale = max(material.mineral.z, 1.);
  vec2 p = local / scale;
  vec2 warp = vec2(mineralNoise(p * .61), mineralNoise(p * .77 + vec2(19., 43.))) - .5;
  vec2 parallax = material.surface.x * (.15 * vec2(-.53, -.85) + .34 * normal * edge + .39 * warp);
  vec2 mineralPoint = p * 1.45 + 1.8 * warp;
  float shallow = mineralNoise(mineralPoint * vec2(1.28, .94) + parallax);
  mat2 rotateLayer = mat2(.81, .59, -.59, .81);
  float middle = mineralNoise(rotateLayer * (mineralPoint * 1.63 + 2.2 * parallax) + vec2(41., 11.));
  float deep = mineralNoise(mineralPoint * vec2(2.95, 2.35) + 3.7 * parallax + vec2(4., 17.));
  float complexity = material.mineral.w;
  float structure = clamp(mix(shallow, .52 * shallow + .32 * middle + .16 * deep, complexity), 0., 1.);
  float depth = material.mineral.x * mix(.74, 1.40, structure);
  float density = material.optics.x;
  float ior = max(1., material.optics.y);

  // Match LiquidGL's rounded-box Snell refraction, with a weaker refractive
  // field through the body driven by the same density formations.
  float incidence = mix(refractionBand, rim * rim * refractionBand, .26) * mix(1.38, 1.51, structure);
  float transmittedAngle = asin(sin(incidence) / ior);
  vec2 bend = normal * tan(incidence - transmittedAngle);
  bend += (1. - 1. / ior) * (warp * 1.8 + vec2(shallow - .5, middle - .5) * .43);
  vec2 displaced = screen + bend * material.optics.z * (13. + 12. * depth);
  vec2 outside = max(-displaced, displaced - backdropSize);
  vec2 samplePoint = mix(displaced, screen, smoothstep(0., 8., max(outside.x, outside.y)));
  vec2 uv = samplePoint / backdropSize;
  vec3 direct = max(lgOpticalDecode(lgSplitOpticalBackdrop(lgOpticalBackdrop(uv), uv, chromaticOffset)), 0.);

  float scatter = clamp(material.optics.w * mix(.96, .64, night) *
    mix(.65, 1.12, structure) * (.80 + .20 * density), 0., 1.);
  vec3 light = direct;
  if (scatter > 0.) {
    vec2 spread = (1.5 + 5. * depth) * vec2(.81, .59);
    vec3 scattered = .5 * (linearBackdrop(samplePoint + spread, backdropSize)
      + linearBackdrop(samplePoint - spread, backdropSize));
    light = mix(direct, scattered, .45 * scatter);
  }

  vec3 absorption = mix(vec3(.54, .39, .30), vec3(2.44, 1.91, 1.58), night);
  vec3 transmission = exp(-absorption * depth * density);
  vec3 tint = material.tintAndNight.rgb;
  vec3 substrate = mix(vec3(.91, .94, .96), vec3(.073, .084, .12), night) * tint;
  substrate *= substrate;
  float illumination = dot(light, vec3(.2126, .7152, .0722));
  float filling = mix(.71 + .18 * scatter, .56 + .30 * scatter, night);
  vec3 color = light * transmission * (1. - filling);
  color += substrate * (filling + .12 * illumination - .11 * structure * density);

  // Each projected layer has its own footprint and parallax. Smaller, more
  // attenuated pockets appear underneath the brighter near-surface ones.
  vec2 lightDirection = vec2(-.53, -.85);
  float angle = .185 * rim * dot(normal, lightDirection);
  vec2 pocketPoint = 2.18 * p + 1.5 * warp;
  float footprint = 2.18 * pixelWidth / scale;
  float backdropLight = dot(direct, vec3(.2126, .7152, .0722));
  vec3 shallowPocket = mineralPocket(pocketPoint + .55 * parallax + vec2(7., 13.), footprint,
    shallow + .14 * (deep - .5), angle, night, illumination, backdropLight, flecks, gemstone);
  vec3 middlePocket = mineralPocket(rotateLayer * (1.34 * pocketPoint + 1.8 * parallax) + vec2(31., 19.), 1.34 * footprint,
    middle + .17 * (shallow - .5), -.64 * angle, night, illumination, backdropLight, flecks, gemstone) * (.69 + .31 * transmission);
  vec3 deepPocket = mineralPocket(1.92 * pocketPoint + 3.65 * parallax + vec2(13., 61.), 1.92 * footprint,
    deep + .20 * (middle - .5), -1.3 * angle, night, illumination, backdropLight, flecks, gemstone) * (.44 + .56 * transmission);
  float spectralDepth = material.mineral.y * (1. - exp(-1.5 * depth));
  // A faint, coherent scattering bed connects nearby pockets to the stone.
  float mineralCloud = smoothstep(.35, .76, structure);
  vec3 cloudColor = mix(vec3(.074, .24, .41), vec3(.24, .11, .37), clamp(warp.x + .5, 0., 1.));
  color += cloudColor * mineralCloud * spectralDepth * mix(.15, .11, night);
  color += (shallowPocket + complexity * (.78 * middlePocket + .54 * deepPocket))
    * spectralDepth * mix(.68, .72, night);
  color = gemEmbeddedInclusions(color, local, pixelWidth, .36 * rim * dot(normal, lightDirection), gemstone.w,
    mix(vec3(.15,.42,.50), vec3(.26,.63,.51), night));

  float f0 = (ior - 1.) / (ior + 1.);
  float fresnel = mix(f0 * f0, 1., pow(1. - cos(incidence), 5.));
  float key = max(0., dot(normal, lightDirection));
  float polishedRim = bezel > 0. ? 1. - smoothstep(.03 * bezel, .36 * bezel, -distanceToEdge) : 0.;
  float edgeLight = (.14 + .86 * key * key) * .49 * fresnel * rim;
  float glint = (.24 + .76 * key * key) * (.54 + .50 * fresnel) * polishedRim;
  color += material.surface.y * material.surface.w * mix(1., .76, night)
    * (edgeLight + glint) * mix(vec3(.86, .93, 1.), direct, .13);

  // Keep the surface usable behind text even with an all-white or all-black
  // source. The bounds converge briefly where the foreground palette flips.
  vec3 luminanceWeights = vec3(.2126, .7152, .0722);
  float luminance = dot(color, luminanceWeights);
  float dayMix = min(2. * night, 1.);
  float nightMix = max(2. * night - 1., 0.);
  float floorLight = mix(mix(.44, .203, dayMix), .012, nightMix);
  float ceiling = mix(mix(.96 + .04 * polishedRim, .23, dayMix),
    .12 + .04 * rim + .32 * polishedRim, nightMix);
  color += max(0., floorLight - luminance);
  color *= min(1., ceiling / max(max(luminance, floorLight), .001));
  return clamp(color, 0., 1.);
}
