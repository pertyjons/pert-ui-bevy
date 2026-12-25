# pert-ui-bevy

A 2D Bevy 0.20 integration plugin for [`pert-ui`](https://github.com/pertyjons/pert-ui).

`pert-ui-bevy` drives the full `pert-ui` engine (retained components, signals,
layout, text shaping and rasterization, focus, keyboard routing, widgets)
through `pert_ui::host::HostIntegration`, while Bevy owns windows, the event
loop, and presentation.

## Status

**Early prototype (Phase 1).** The UI is rasterized on the CPU and drawn over the
primary window. IME and multi-window support are missing. See
[plans/bevy-0.20-plugin-plan.md](plans/bevy-0.20-plugin-plan.md) for the full
architecture and phased roadmap.

- Current repository layout expects a sibling checkout of `pert-ui` at
  `../pert-ui` until `pert-ui` is published.
- Targets **Bevy 0.20** (`0.20.1`) and Rust `1.101.0` (Edition 2024).

## Architecture at a glance

- **`MainWorld` (`NonSendMut<PertUiHost>`):** Owns `pert_ui::Runtime` on the
  main thread, drives `HostIntegration` with a monotonic real-time clock,
  produces immutable `Arc<DisplayList>` snapshots with a revision counter only
  when `needs_paint()` is true, and publishes `PertUiInputState` for game input
  arbitration.
- **Presentation:** Phase 1 rasterizes damaged `DisplayList` scenes in the main
  world via `pert-ui-cpu` into an `Rgba8UnormSrgb` Bevy `Image` asset, and the
  `RenderApp` composites it over the window's cameras with premultiplied alpha; later
  phases swap in a surface-free `pert-ui-wgpu` `SceneRenderer` behind the same
  cached-texture composite contract.

## Quick check

```bash
cargo run --example farseed      # star systems from numbers: a planet, a bridge with panels in the scene, a galaxy map, a market, a ship and an about window
cargo run --example standalone   # reactive desktop UI
cargo run --example hud_3d       # transparent HUD over a 3D scene
cargo test
cargo clippy --all-targets
```

The same examples run in a browser; see
[apps/web-demos](apps/web-demos/README.md) for how to build them and what is
missing there.

## License

Dual-licensed under MIT or Apache-2.0, matching `pert-ui` and Bevy.
