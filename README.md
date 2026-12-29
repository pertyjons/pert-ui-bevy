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

## A camera inside a UI panel

Run `cargo run --example preview`. Resize the window and press Space to pause
or resume the rotating cube. The [example](examples/preview/main.rs) uses a
Bevy camera with an image target, a rounded clip and UI marks over the image.
The application owns the camera and sizes its target in physical pixels.

Register the target once in a Bevy system with
`mut textures: ResMut<PertUiExternalTextures>`. Keep the returned ID in the
component. In its paint method use a local logical rectangle.

```rust
// In the system that creates the camera target
let id = textures.register(target.clone(), TextureUpdate::EveryFrame)?;

// In the component's paint method
painter.draw_external_texture(
    self.id,
    Rect::from_size(painter.size()),
    ExternalTextureOptions::new().with_alpha(ExternalTextureAlpha::Opaque),
);
```

- Use a single-sampled, filterable 2D color image with a sampleable view.
  The example uses `Image::new_target_texture` with `Rgba8UnormSrgb`.
  Use premultiplied alpha for transparent content.
- The registry retains the handle. Use `replace` for another handle under
  the same ID and `unregister` to release it. A recreated GPU texture or
  view is rebound automatically, including after device recovery.
- Choose `TextureUpdate::OnRequest` for occasional updates. Call
  `mark_dirty(id)` when the camera or an upload changes pixels in place.
  Switch policies with `set_update`. The app drives redraws in reactive mode.
- `EveryFrame` encodes the whole referencing scene on each rendered frame
  while the source is available. It reuses the prepared display list.
  References in invisible layers count too. Pause the source or remove its
  draw command when the panel closes.
- A scene using external images draws after all cameras and before the
  window composite. Keep UI that cameras must sample this frame in a separate
  scene without external images. Avoid camera feedback loops. Chaining
  two scenes that both use external images is unsupported. Their relative
  order is unspecified, so the reader may cache the previous frame.
- Hiding the primary window pauses only its UI texture. Other hosts can
  keep drawing. After a GPU encode error, even a live scene waits for a new
  UI frame, target or binding, or an explicit `mark_dirty`, before retrying.
- The CPU presenter, an absent registry and unresolved images supply transparent black (opaque
  black with `Opaque`). Unsupported GPU inputs and direct self-reference
  also report errors in `PertUiDiagnostics`. There is no GPU readback.

## Solid interfaces in 3D

[`crates/pert-ui-bevy-3d`](crates/pert-ui-bevy-3d/README.md) is an experiment that
skips the 2D picture: components become entities and drawing commands become
meshes, lit by the scene. It is a separate crate, so this one does not need Bevy's
PBR renderer. An application that owns a `PertUiHost` itself, as that crate and the
`cube` example do, has `PertUiWaker` to wake a reactive event loop for it.

## Quick check

```bash
cargo run --example farseed      # star systems from numbers: a planet, a bridge with panels in the scene, a ship to fly, a galaxy map, a market, a ship and an about window
cargo run --example cube         # a cube with panels on its sides that bend, color and spin it, lit in its color, and a frame rate gauge
cargo run --example preview      # a 3D camera inside a rounded UI panel
cargo test
cargo clippy --all-targets
```

Run `cargo run --example farseed -- --market` and select a good to see its price
history. The plot fits its margins to the labels and legend so the latest day
reaches the right edge. In the cube demo, the needle glides between readings
while the text shows the latest frame rate and mean frame time, even above
120 fps.

The same examples run in a browser; see
[apps/web-demos](apps/web-demos/README.md) for how to build them and what is
missing there.

## License

Dual-licensed under MIT or Apache-2.0, matching `pert-ui` and Bevy.
