#version 450
// SPDX-License-Identifier: AGPL-3.0-or-later
// Mineral Glass demo/demo.js, makeBackdrop + startElders (Chapter I).
// Render the moving 1200×760 artwork into a sampleable texture. Soften
// the edges here, before refraction, rather than blurring the finished stone.
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 color;
layout(push_constant) uniform Frame { vec2 size; float seconds; float scale; };
const vec3 colors[8] = vec3[](
    vec3(110,156,200), vec3(164,132,198), vec3(104,196,174), vec3(202,156,118),
    vec3(230,193,90), vec3(118,186,228), vec3(212,144,176), vec3(132,208,156)
);

void main() {
    const vec2 extent = vec2(1200,760);
    vec2 p = uv * extent;
    float d = dot(p, extent) / dot(extent, extent);
    vec3 sky = vec3(42,33,64);
    vec3 col = d < .55 ? mix(vec3(20,26,44), sky, d/.55) : mix(sky, vec3(14,42,51), (d-.55)/.45);
    for (int i = 0; i < 9; ++i) {
        float x = mod(i * 157. + seconds * (12. + i * 3.), extent.x + 240.) - 120.;
        float y = extent.y * (.2 + .6 * fract(i * .37)) + sin(seconds * .4 + i) * 40.;
        float r = 34. + (i % 4) * 22.;
        col = mix(col, colors[i % 8], (1. - smoothstep(r-9., r+9., length(p-vec2(x,y)))) / 3.);
    }
    for (int i = 0; i < 8; ++i) {
        float y = extent.y * (i + .7) / 8.4 + sin(p.x * .008 + seconds * (.5 + i * .07) + i * 1.7) * 46.
                + sin(p.x * .021 - seconds * .3 + i) * 14.;
        float dist = abs(p.y - y);
        col = mix(col, colors[i], .62 * exp(-dist * dist / 66.));
    }
    color = vec4(col / 255., 1.);
}
