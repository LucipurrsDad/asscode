// SPDX-License-Identifier: AGPL-3.0-or-later
// Host for the animated materials (SlimeGL, RiptideGL). The cores return a
// surface colour, a refraction offset in logical pixels and an opacity; the
// single backdrop read and the blend happen here.
//
// Uniform packing
//   SlimeGL    opticalParameters  transparency, refraction, swirl, viscosity
//              opticalDetail      drips, bubbles, bubble size, size randomness
//              opticalSurface.xy  glow, eye fade (set by the eye host)
//              opticalTime.xy     time, flow phase
//              opticalHost        [0] eye centre xy (logical px), eye radius, seed
//                                 [1] left pose  [2] right pose  [3] eye shapes
//   RiptideGL  opticalParameters  transparency, refraction, depth, clarity
//              opticalDetail      wave height, scale, steepness, turbulence
//              opticalSurface     sunlight, moonlight, light bearing, unused
//              opticalFlecks      water colour, reflection, roughness, wildlife density
//              opticalGemstone    current bearing, ripples, caustic intensity, caustic scale
//              opticalExtra       foam density, foam intensity, plankton density, plankton glow
//              opticalTime        motion, caustic, current phases, lightning flash
//              opticalHost[0]     wildlife host flag, unused, unused, seed
//   RetroGL    opticalParameters  pixel size, colour depth, palette, transparency
//              opticalDetail      scanlines, persistence, curvature, refraction
//              opticalExtra.xy    arcade frame size in texels
//              opticalHost[0].w   seed
//              retroFrame         the arcade frame
const int LG_SLIME_MODEL = 13;
const int LG_RIPTIDE_MODEL = 14;
const int LG_RETRO_MODEL = 15;

bool lgAnimatedModel(int model)
{
    return model == LG_SLIME_MODEL || model == LG_RIPTIDE_MODEL || model == LG_RETRO_MODEL;
}

vec3 lgAnimatedDisplay(vec3 linearLight)
{
    vec3 c = max(linearLight, 0.0);
    return mix(12.92 * c, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

// The cores author display-referred colours and FabGUI blends them over the
// page in that space; blend the same way, then return to working light.
vec3 lgCompositeAnimated(vec3 rgb, float opacity, vec2 bend, vec2 screen, vec2 screenSize)
{
    vec3 behind = lgAnimatedDisplay(lgOpticalBackdropLinear(clamp((screen + bend) / screenSize, 0.0, 1.0)));
    return mix(behind, rgb, clamp(opacity, 0.0, 1.0));
}

vec4 lgHostedEye(vec2 local, vec2 size, float eyeRadius, vec4 pose, vec2 shape, float aa)
{
    vec2 center = opticalHost[0].xy + pose.xy * opticalHost[0].z;
    float margin = 1.24 * eyeRadius * shape.y;
    center.y = clamp(center.y, margin, max(margin, size.y - margin));
    return slimeEye(local, center, eyeRadius, pose, shape, aa);
}

// Returns linear working light. All lengths are logical pixels, +Y down.
vec3 lgShadeAnimatedMaterial(vec2 local, vec2 size, float edgeDistance, vec2 normal,
                             vec2 screen, vec2 screenSize, float pixelWidth)
{
    float aa = max(pixelWidth * 0.65, 0.35);
    float seed = opticalHost[0].w;
    vec3 display;
    if (opticalModel == LG_SLIME_MODEL) {
        SlimeSurface surface = shadeSlime(local, size, normal, edgeDistance, aa, seed, opticalTime.xy,
            opticalParameters, opticalDetail, opticalSurface.x);
        display = lgCompositeAnimated(surface.gel, surface.opacity, surface.bend, screen, screenSize);
        if (opticalHost[0].z > 0.0) {
            float eyeRadius = opticalHost[0].z;
            vec4 left = lgHostedEye(local, size, eyeRadius, opticalHost[1], opticalHost[3].xy, aa);
            vec4 right = lgHostedEye(local, size, eyeRadius * 0.92,
                opticalHost[2] * vec4(1.087, 1.0, 1.0, 1.0), opticalHost[3].zw, aa);
            // opticalSurface.y fades the pair while it moves to a new spot.
            display = mix(display, left.rgb, left.a * opticalSurface.y);
            display = mix(display, right.rgb, right.a * opticalSurface.y);
        }
    } else if (opticalModel == LG_RETRO_MODEL) {
        RetroSettings settings = RetroSettings(opticalParameters, opticalDetail);
        RetroCell cell = retroCell(local, size, seed, settings, max(opticalExtra.xy, vec2(1.0)));
        RetroSurface surface = shadeRetro(LG_SAMPLE(retroFrame, cell.uv), cell, local, settings);
        display = lgCompositeAnimated(surface.screen, surface.opacity, surface.bend, screen, screenSize);
    } else {
        OceanSettings settings = OceanSettings(opticalParameters, opticalFlecks.xyz, opticalDetail,
            opticalGemstone.xy, opticalGemstone.zw, opticalExtra.xy,
            vec4(opticalSurface.xyz, opticalTime.w), opticalExtra.zw,
            opticalHost[0].x > 0.5 ? opticalFlecks.w : 0.0);
        OceanSurface surface = shadeRiptide(local, size, normal, edgeDistance, aa, seed, opticalTime.xyz, settings);
        display = lgCompositeAnimated(surface.water, surface.opacity, surface.bend, screen, screenSize);
    }
    return lgSrgbToLinear(clamp(display, 0.0, 4.0));
}
