// SPDX-License-Identifier: MIT
// Adapted from liquidGL, Copyright (c) NaughtyDuk (88f681a).
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

vec3 shadeLiquid(vec2 local, vec2 size, float distanceToEdge, vec2 normal,
                 vec2 screen, vec2 backdropSize, float bevel, float bezel, float refractionWidth,
                 vec2 chromaticOffset)
{
    float edge = bevel > 0.0 ? 1.0 - smoothstep(0.0, bevel, -distanceToEdge) : 0.0;
    float offsetAmount = edge * opticalParameters.x * refractionWidth * 0.125
                       + pow(edge, 10.0) * opticalParameters.y * bezel;
    float centerBlend = smoothstep(0.15, 0.45, length((local - size * 0.5) / size.y));
    vec2 bend = normal * offsetAmount * centerBlend * opticalRefraction;
    vec2 mapped = screen + (local - size * 0.5) * (1.0 / opticalParameters.w - 1.0) * min(opticalRefraction, 1.0);
    vec2 displaced = mapped + bend;
    vec2 outside = max(-displaced, displaced - backdropSize);
    vec2 uv = mix(displaced, mapped, smoothstep(0.0, 8.0, max(outside.x, outside.y))) / backdropSize;
    // The source resolves five taps when frost is zero. The shared Kawase
    // pass handles frost here; this resolve keeps its refraction sampling.
    vec2 texel = halfpixel * 2.0;
    vec3 col = lgOpticalBackdrop(uv)
        + lgOpticalBackdrop(uv + vec2(texel.x, 0.0)) + lgOpticalBackdrop(uv - vec2(texel.x, 0.0))
        + lgOpticalBackdrop(uv + vec2(0.0, texel.y)) + lgOpticalBackdrop(uv - vec2(0.0, texel.y));
    col *= 0.2;
    col = lgSplitOpticalBackdrop(col, uv, chromaticOffset * opticalParameters.z);
    // Fixed phase of the original two lights (t = 5 s). Drawing the same
    // surface twice is deterministic and never forces a compositor repaint.
    vec2 point = local / size;
    float glint = (1.0 - smoothstep(0.0, 0.4, distance(point, vec2(1.005, 0.542)))) * 0.1
        + (1.0 - smoothstep(0.0, 0.4, distance(point, vec2(0.212, 0.824)))) * 0.08;
    return lgOpticalEncode(lgOpticalDecode(col) + glint * opticalSurface.x);
}
