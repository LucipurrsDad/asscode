// MacTahoe Liquid KDE — Acrylic Glass lens + chromatic distortion helpers

#ifndef LIQUIDGLASS_DISTORT_GLSL
#define LIQUIDGLASS_DISTORT_GLSL

float lgRefractionFalloff(float inside, float bevelWidth, float refractionWidth)
{
    if (bevelWidth <= 0.0 || refractionWidth <= 0.0) return 0.0;
    float edge = 1.0 - smoothstep(0.0, bevelWidth, inside);
    float refraction = 1.0 - smoothstep(0.0, refractionWidth, inside);
    return edge * edge * mix(edge, refraction, 0.5);
}

vec2 lgBevelLensUV(vec2 uv, vec2 normal, vec2 backgroundSize, float inside,
                   float bevelWidth, float bezelWidth, float refractionDepth, float strength, float falloff)
{
    if (falloff <= 0.0 || strength <= 0.0) return uv;
    // A circular convex rim travels along the SDF normal, independent of the
    // long axis. The shallower refraction fades out over the same bevel.
    float rim = 1.0 - clamp(inside / bevelWidth, 0.0, 1.0);
    float crown = 1.0 - sqrt(max(0.0, 1.0 - rim * rim));
    float displacement = strength * falloff * (3.5 * refractionDepth + 16.0 * bezelWidth * crown);
    vec2 textureNormal = vec2(normal.x, -normal.y);
    return clamp(uv - textureNormal * displacement / backgroundSize, 0.0, 1.0);
}

vec2 lgDockLensDirection(vec2 normal, vec2 point, vec2 halfSize)
{
    // Preserve the Dock's diagonal lens without pulling toward the far ends
    // of long panels. The bands and displacement still use shared geometry.
    vec2 local = point / max(halfSize, vec2(1.0));
    vec2 radial = local / max(length(local), 0.001);
    return normalize(mix(normal, radial, 0.65));
}

vec3 lgApplyRgbDrift(sampler2D texUnit,
                     vec3 baseColor,
                     vec2 lensUV,
                     vec2 outwardNormal,
                     vec2 blurSizePx,
                     float rgbDriftStrength,
                     float edgeQ)
{
    vec2 safeSize = max(blurSizePx, vec2(1.0));
    vec2 drift = outwardNormal * (rgbDriftStrength / safeSize);

    float r = LG_SAMPLE(texUnit, clamp(lensUV + drift, 0.0, 1.0)).r;
    float g = LG_SAMPLE(texUnit, clamp(lensUV + drift * 0.30, 0.0, 1.0)).g;
    float b = LG_SAMPLE(texUnit, clamp(lensUV - drift * 0.25, 0.0, 1.0)).b;

    return mix(baseColor, vec3(r, g, b), edgeQ);
}

#endif
