// SPDX-License-Identifier: GPL-3.0-or-later
// Refine the existing fleck color before its original coverage is applied.
vec3 lgFleckColor(vec3 color, vec2 position, vec2 offset, float width, float seed,
                  float coverage, float backdropLight, vec4 settings, bool crystalline)
{
    bool stripes = settings.x > 0.5 && settings.y > 0.0;
    if (!stripes && settings.w <= 0.0) return color;

    // Sample the continuous field before gating by subpixel fleck coverage.
    vec2 pixelSpan = stripes ? fwidth(position) : vec2(0.0);
    if (coverage <= 0.0) return color;
    vec2 axis = normalize(1.0 - 4.0 * abs(fract(seed + vec2(0.0, 0.25)) - 0.5));
    float across = dot(offset, axis) / width;
    if (stripes) {
        // Filter the projected phase in screen space. Use the continuous
        // coordinates for derivatives so crossing a cell boundary is safe.
        float footprint = dot(pixelSpan, abs(axis)) / width;
        float resolved = 1.0 - smoothstep(0.19, 0.5, footprint / settings.z);
        float triangle = 1.0 - 4.0 * abs(fract(across / settings.z + seed) - 0.5);
        float band = triangle * (1.5 - 0.5 * triangle * triangle);
        color *= 1.0 + 0.65 * settings.y * resolved * band;
    }
    if (settings.w > 0.0) {
        float light = smoothstep(0.025, 0.90, backdropLight);
        // Opal catches a broad pearly reflection; Sapphire has a narrow
        // reflective facet. Neither shifts the fleck along a rainbow.
        float facet = abs(across - 0.09);
        float sheen = crystalline ? 1.0 - smoothstep(0.025, 0.17, facet)
                                  : 1.0 - smoothstep(0.08, 0.56, facet);
        float response = settings.w * light * (0.22 + 0.78 * sheen);
        float peak = max(color.r, max(color.g, color.b));
        color = mix(color, vec3(peak), (crystalline ? 0.075 : 0.12) * response);
        color *= 1.0 + (crystalline ? 0.80 : 0.88) * response;
    }
    return color;
}
