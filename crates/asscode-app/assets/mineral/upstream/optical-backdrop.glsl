// SPDX-License-Identifier: GPL-3.0-or-later
#ifndef LG_WALLPAPER_BACKDROP
uniform int opticalModel;
uniform int opticalTransfer; // 0 = sRGB, 1 = linear, 2 = gamma 2.2, 3 = ST 2084 PQ
uniform vec2 opticalRange; // transfer span and black offset in reference-white units
uniform mat3 opticalToWorking;
uniform mat3 opticalFromWorking;
uniform bool opticalLightInk;
uniform float opticalScale;
uniform vec4 opticalParameters;
uniform vec4 opticalDetail;
uniform vec4 opticalSurface;
uniform vec4 opticalFlecks;
uniform vec4 opticalGemstone;
uniform vec4 opticalExtra;
uniform vec4 opticalTime; // animated materials: host-accumulated phases
uniform mat4 opticalHost; // animated materials: per-surface seed and hosted features
uniform vec4 opticalCut;       // gem cut: kind, stone height px (0 = fit), facet depth, orientation rad
uniform vec4 opticalCutOptics; // gem cut: facet sharpness, internal reflection, dispersion, unused
#endif

const float lgPqM1 = 2610.0 / 16384.0;
const float lgPqM2 = 2523.0 / 32.0;
const float lgPqC1 = 3424.0 / 4096.0;
const float lgPqC2 = 2413.0 / 128.0;
const float lgPqC3 = 2392.0 / 128.0;

vec3 lgSrgbToLinear(vec3 c)
{
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec3 lgOpticalDecode(vec3 encoded)
{
    vec3 c = encoded;
    if (opticalTransfer == 0) c = lgSrgbToLinear(max(c, 0.0));
    if (opticalTransfer == 2) c = pow(max(c, 0.0), vec3(2.2));
    if (opticalTransfer == 3) {
        vec3 p = pow(clamp(c, 0.0, 1.0), vec3(1.0 / lgPqM2));
        c = pow(max(p - lgPqC1, 0.0) / (lgPqC2 - lgPqC3 * p), vec3(1.0 / lgPqM1));
    }
    return opticalToWorking * (c * opticalRange.x + opticalRange.y);
}

vec3 lgOpticalEncode(vec3 linearLight)
{
    vec3 c = (opticalFromWorking * linearLight - opticalRange.y) / opticalRange.x;
    // Floating-point linear scene targets must retain HDR headroom and
    // scRGB's signed out-of-gamut samples until KWin's final tone mapping.
    if (opticalTransfer == 1) return c;
    c = clamp(c, 0.0, 1.0);
    if (opticalTransfer == 2) return pow(c, vec3(1.0 / 2.2));
    if (opticalTransfer == 3) {
        vec3 p = pow(c, vec3(lgPqM1));
        return pow((lgPqC1 + lgPqC2 * p) / (1.0 + lgPqC3 * p), vec3(lgPqM2));
    }
    return mix(12.92 * c, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

#ifndef LG_WALLPAPER_BACKDROP
vec3 lgOpticalBackdrop(vec2 topLeftUV)
{
    // All authored coordinates are y-down. The compositor capture is GL
    // bottom-up; flip only here. The capture is the already composited scene
    // behind the window and the Kawase result, so do not blend it a second time.
    return LG_SAMPLE(texUnit, clamp(vec2(topLeftUV.x, 1.0 - topLeftUV.y), 0.0, 1.0)).rgb;
}
#endif

vec3 lgOpticalBackdropLinear(vec2 uv)
{
    return max(lgOpticalDecode(lgOpticalBackdrop(uv)), 0.0);
}

vec3 lgSplitOpticalBackdrop(vec3 color, vec2 uv, vec2 separation)
{
    if (dot(separation, separation) > 0.0) {
        color.r = lgOpticalBackdrop(uv - separation).r;
        color.b = lgOpticalBackdrop(uv + separation).b;
    }
    return color;
}
