# Mineral Glass in AssCode

The desktop embeds the material sources from [TheAssFoundation/mineral-glass at
73c05dd](https://github.com/TheAssFoundation/mineral-glass/tree/73c05ddf063d6af62080db23fd9a4ed3dde987a6).
`upstream/` contains the original `effect/shaders/*.glsl` used by this host,
`demo/mineralGL/slime-eyes.js` and `shared/retro-games.js`. The JavaScript runs
locally in QuickJS with no application, file or network bindings.

`showcase.frag` adapts the Chapter I canvas artwork from `demo/demo.js` to a
Vulkan background pass. `pane.vert` draws a full-screen triangle. `pane.frag`
supplies logical coordinates, material presets, the sampled backdrop, animation
phases, eye poses and arcade pixels to the original optics. Classic Glass uses
the upstream lens and highlight functions directly. Each other selection
specializes the same optical material entry point by its upstream model ID.

The sources retain their individual terms. See [Mineral Glass credits](upstream/NOTICE.md),
the shader headers (including the [LiquidGL MIT notice](upstream/liquid-material.glsl)),
[GPL v2](upstream/GPL-2.0.txt), the AssCode repository's GPL v3 `LICENSE` and
[AGPL v3](upstream/AGPL-3.0.txt). The demo adaptation and original animated
materials and simulations are AGPL-3.0-or-later. [QuickJS](upstream/QuickJS-LICENSE)
and [rquickjs](upstream/rquickjs-LICENSE) are MIT licensed.

On a hardware Vulkan 1.3 desktop, run the GTK material check separately:

```sh
mkdir -p /tmp/opencode
cargo test --locked -p asscode-app mineral_glass_renders_in_workspace -- --ignored --test-threads=1
```

The check uses a temporary profile. Set `ASSCODE_MATERIAL_PROOF` to an existing
directory to save the rendered textures and GTK views for visual review.
