#version 450
// AssCode host for Mineral Glass 73c05dd. Same top-left sRGB input as
// widgets/wallpaper-material.glsl. Specialize the model at pipeline creation.
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
layout(constant_id = 0) const int opticalModel = 0;
layout(binding = 0) uniform sampler2D backdrop;
layout(std430, binding = 1) readonly buffer Arcade { uint pixels[]; };
layout(push_constant) uniform Frame {
    vec2 paneSize;
    float seconds;
    float opticalScale;
    vec4 leftEye, rightEye, eyeShape;
};

#define LG_WALLPAPER_BACKDROP
#define LG_SAMPLE(tex, coord) texture(tex, coord)
const int opticalTransfer = 0;
const vec2 opticalRange = vec2(1., 0.);
const mat3 opticalToWorking = mat3(1.), opticalFromWorking = mat3(1.);
const float opticalRefraction = 1., rgbDriftStrength = 2.5;
const vec4 opticalCut = vec4(0.), opticalCutOptics = vec4(0.);
const bool opticalLightInk = opticalModel != 2 && opticalModel != 4 && opticalModel != 10 && opticalModel != 11;
vec4 opticalParameters, opticalDetail, opticalSurface, opticalFlecks, opticalGemstone, opticalExtra, opticalTime;
mat4 opticalHost;
vec2 halfpixel;

vec3 lgOpticalBackdrop(vec2 topLeftUV) {
    return texture(backdrop, topLeftUV).rgb;
}

// The original arcade buffer has one RGBA texel per virtual pixel.
vec4 arcadePixel(vec2 coord) {
    ivec2 p = clamp(ivec2(coord * vec2(160,90)), ivec2(0), ivec2(159,89));
    return unpackUnorm4x8(pixels[p.y * 160 + p.x]);
}

#include "upstream/distort.glsl"
#include "upstream/highlight.glsl"
#include "upstream/optical-backdrop.glsl"
#include "upstream/liquid-material.glsl"
#include "upstream/fleck-optics.glsl"
#include "upstream/gemstone-optics.glsl"
#include "upstream/opal-material.glsl"
#include "upstream/mineral-material.glsl"
#include "upstream/geological-material.glsl"
#include "upstream/slime.glsl"
#include "upstream/riptide.glsl"
#include "upstream/retro.glsl"
#undef LG_SAMPLE
#define LG_SAMPLE(tex, coord) arcadePixel(coord)
#include "upstream/animated-material.glsl"
#undef LG_SAMPLE
#include "upstream/gem-cut.glsl"
#include "upstream/optical-material.glsl"

// Uniform packing from demo/mineralGL/shared-materials.js and
// effect/materialmodels.h, using the Chapter I animation hosts.
void configure() {
    halfpixel = .5 / (paneSize * opticalScale);
    opticalParameters = vec4(1,0,0,0);
    opticalDetail = vec4(1,1,.72,0);
    opticalSurface = opticalFlecks = opticalGemstone = opticalExtra = opticalTime = vec4(0.);
    opticalHost = mat4(0.);
    opticalHost[0].w = 17. + 7. * (opticalModel - 1);
    if (opticalModel == 1) {
        opticalParameters = vec4(1,4,.25,1.04);
        opticalSurface.x = 1.;
    } else if (opticalModel == 2 || opticalModel == 3) {
        opticalParameters = vec4(1,1.45,.86,.48);
        opticalDetail = vec4(1,.84,62,.78);
        opticalSurface = vec4(.8,.8,0,.88);
        opticalFlecks = opticalModel == 2 ? vec4(1,.12,.28,.35) : vec4(1,.15,.30,.4);
        opticalGemstone = vec4(1,0,opticalFlecks.w,0);
    } else if (opticalModel == 4) {
        opticalDetail = vec4(.5,.5,.5,.42);
        opticalSurface = vec4(.5,.5,.6,.62);
        opticalFlecks = vec4(.5,.6,.55,.5);
        opticalGemstone = vec4(.88,1,0,0);
        opticalExtra = vec4(1,.6,0,0);
    } else if (opticalModel == 5) {
        opticalDetail = vec4(.58,.5,.5,.45);
        opticalSurface = vec4(.55,2.6,120,.72);
        opticalFlecks = vec4(.7,.55,.6,.7);
        opticalGemstone = vec4(.9,1,0,0);
    } else if (opticalModel == 6) {
        opticalFlecks = vec4(1,.34,.24,.24);
        opticalGemstone = vec4(1,0,.24,0);
    } else if (opticalModel == 8) {
        opticalParameters.y = sin(seconds * (6.2831853 / 9.));
    } else if (opticalModel == 9) {
        opticalSurface = vec4(0,72,.5,.35);
        opticalFlecks.x = .5;
    } else if (opticalModel == 12) {
        opticalFlecks = vec4(1,.24,.26,.35);
        opticalGemstone = vec4(1,.25,.35,.44);
    } else if (opticalModel == LG_SLIME_MODEL) {
        opticalParameters = vec4(.30,.2,.63,.69);
        opticalDetail = vec4(.55,.62,1,.74);
        opticalSurface = vec4(.57,1,0,0);
        opticalTime = vec4(seconds,seconds*.65,0,0);
        opticalHost[0].xyz = vec3(paneSize * vec2(.63,.47), min(24., paneSize.y * .16));
        opticalHost[1] = leftEye;
        opticalHost[2] = rightEye;
        opticalHost[3] = eyeShape;
    } else if (opticalModel == LG_RIPTIDE_MODEL) {
        opticalParameters = vec4(.42,.25,.56,.7);
        opticalDetail = vec4(.56,76,.46,.4);
        opticalSurface = vec4(.65,0,radians(232.),0);
        opticalFlecks = vec4(.48,.6,.31,.56);
        opticalGemstone = vec4(radians(28.),.56,.56,49);
        opticalExtra = vec4(.43,.61,0,.46);
        opticalTime = seconds * .66 * vec4(1,.54,.52,0);
        opticalHost[0].x = 1.;
    } else if (opticalModel == LG_RETRO_MODEL) {
        opticalParameters = vec4(paneSize.y / 90.,2,0,.35);
        opticalDetail = vec4(.35,.4,0,0);
        opticalExtra = vec4(160,90,0,0);
    }
}

void main() {
    configure();
    vec2 p = (uv - .5) * paneSize;
    vec2 q = abs(p) - paneSize * .5 + 15.;
    vec2 outside = max(q, 0.);
    float inside = 15. - length(outside) - min(max(q.x, q.y), 0.);
    vec2 normal = sign(p) * (length(outside) > 0. ? normalize(outside) :
        (q.x > q.y ? vec2(1.,0.) : vec2(0.,1.)));
    const float bevel = 42., bezel = 8., depth = 52.;
    float falloff = lgRefractionFalloff(inside, bevel, depth);
    vec3 c;
    if (opticalModel == 0) {
        vec2 lookup = lgBevelLensUV(vec2(uv.x,1.-uv.y), normal, paneSize, inside, bevel, bezel, depth, .075, falloff);
        lookup.y = 1. - lookup.y;
        c = lgSplitOpticalBackdrop(lgOpticalBackdrop(lookup), lookup, normal * rgbDriftStrength * falloff / paneSize);
    } else {
        vec2 extent = paneSize * opticalScale;
        c = lgShadeOpticalMaterial(uv * extent, extent, -inside * opticalScale, normal,
                                  uv * extent, extent, bevel * opticalScale, bezel * opticalScale,
                                  depth * opticalScale, falloff);
    }
    color = vec4(lgApplyHighlight(c, inside, normal, 2., .55), 1.);
}
