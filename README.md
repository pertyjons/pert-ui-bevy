# pert-ui-bevy

A 2D Bevy 0.20 integration plugin for [`pert-ui`](https://github.com/pertyjons/pert-ui).

`pert-ui-bevy` drives the full `pert-ui` engine (retained components, signals,
layout, text shaping and rasterization, focus, keyboard routing, widgets)
through `pert_ui::host::HostIntegration`, while Bevy owns windows, the event
loop, and presentation.

**[Try the demos in a browser](https://pertyjons.github.io/pert-ui-bevy/)** with WebGPU:
[Farseed](https://pertyjons.github.io/pert-ui-bevy/demo.html?demo=farseed) and
[the cube](https://pertyjons.github.io/pert-ui-bevy/demo.html?demo=cube).

| Farseed: star systems from numbers | Flight, with live instruments |
|---|---|
| ![A ringed planet between panels with charts and dials](docs/images/farseed-planet.webp) | ![A planet ahead, above gauges, a scanner and a compass](docs/images/farseed-flight.webp) |
| **The bridge: a curved deck in the 3D scene** | **The cube: panels on the sides of what they edit** |
| ![An instrument deck in front of a planet](docs/images/farseed-bridge.webp) | ![A glowing blue cube with sliders on its side](docs/images/cube.webp) |

## Status

**Early prototype.** The UI is drawn on the GPU by `pert-ui-wgpu`, or on the CPU
when the GPU lacks something. Windows and macOS are untested. It covers the primary window. IME and multi-window support are missing. See
[plans/bevy-0.20-plugin-plan.md](plans/bevy-0.20-plugin-plan.md) for the full
architecture and phased roadmap.

- `pert-ui` is taken from the `main` branch of
  [its repository](https://github.com/pertyjons/pert-ui) until it is published.
- **Browsers need WebGPU.** Enable Bevy's `webgpu` feature. WebGL 2 is not
  supported: it lacks the storage buffers that `pert-ui-wgpu` uses.
- Targets **Bevy 0.20** (`0.20.1`) and Rust `1.101.0` (Edition 2024).

## Architecture at a glance

- **`MainWorld` (`NonSendMut<PertUiHost>`):** Owns `pert_ui::Runtime` on the
  main thread, drives `HostIntegration` with a monotonic real-time clock,
  produces immutable `Arc<DisplayList>` snapshots with a revision counter only
  when `needs_paint()` is true, and publishes `PertUiInputState` for game input
  arbitration. Panels claim the pointer, also between their controls. Mark the
  elements that fill the window of a HUD with `Element::with_pass_through`, or
  the game gets no clicks; see `examples/cube/main.rs`. A press outside the panels
  releases keyboard focus.
- **Presentation:** the `RenderApp` draws damaged `DisplayList` scenes with
  `pert-ui-wgpu` into a cached `Rgba8UnormSrgb` texture, and composites it over the
  window's cameras with premultiplied alpha. `pert-ui-cpu` fills the same texture
  from the main world as the fallback. `PertUiConfig::with_renderer` selects it.

## Quick check

```bash
cargo run --example farseed      # star systems from numbers: a planet, a bridge with panels in the scene, a ship to fly, a galaxy map, a market, a ship and an about window
cargo run --example cube         # a cube with panels on its sides that bend, color and spin it, lit in its color, and a frame rate gauge
cargo test
cargo clippy --all-targets
```

The same examples run in a browser; see
[apps/web-demos](apps/web-demos/README.md) for how to build them and what is
missing there.

## License

Dual-licensed under MIT or Apache-2.0, matching `pert-ui` and Bevy.
