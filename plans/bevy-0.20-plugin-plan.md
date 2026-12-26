# `pert-ui-bevy` — Bevy 0.20 2D Plugin Plan

## Goal

Integrate the full `pert-ui` engine (`pert-ui-core`, `pert-ui-runtime`,
`pert-ui-widgets`, `pert-ui-scene`, layout, signals, text, focus, input, IME)
as a 2D Bevy 0.20 plugin where Bevy owns the window, event loop, and final
rendering — supporting both:

1. **Standalone desktop UI applications** running inside Bevy.
2. **2D and 3D game HUD overlays** rendered over Bevy cameras.

All code in this repository uses only `pert-ui`'s public APIs (initially via a
dependency on its Git repository, later via published crate
versions). No Bevy types leak into `pert-ui`.

## Architectural summary

```text
                    Bevy 0.20 App
 ┌───────────────────────────────────────────────────────┐
 │ MainWorld (main thread)                               │
 │                                                       │
 │  Bevy Window, RawWinitWindowEvent / Input, Time       │
 │                │                         ▲            │
 │                ▼                         │            │
 │  PertUiPlugin (PreUpdate / PostUpdate)   │            │
 │  NonSendMut<PertUiHost>                  │            │
 │    - pert_ui::Runtime (HostIntegration)  │            │
 │    - monotonic clock, bounded settle     │            │
 │    - IME/cursor/clipboard/wake adapters  │            │
 │    - PertUiInputState (HUD arbitration)  │            │
 │                │                         │            │
 │                ▼                         │            │
 │  Arc<DisplayList> + revision             │            │
 └────────────────┬──────────────────────────────────────┘
                  │ ExtractSchedule (Send + Sync)
 ┌────────────────▼──────────────────────────────────────┐
 │ RenderApp                                             │
 │                                                       │
 │  pert-ui-wgpu SceneRenderer -> cached Rgba8UnormSrgb  │
 │  texture (fallback: pert-ui-cpu in the MainWorld)     │
 │                │                                      │
 │                ▼                                      │
 │  Premultiplied alpha composite after tonemapping      │
 │  (RenderGraph after camera_driver, or Core2d/Core3d)  │
 └───────────────────────────────────────────────────────┘
```

### Core invariants & verified Bevy 0.20 / `pert-ui` constraints

These constraints were verified directly against `pert-ui` (`0.3.212`, `wgpu 31`,
`winit 0.30.13`, Rust `1.101.0`) and Bevy `0.20.1` (`wgpu 30`, `winit 0.30.13`,
schedule-based rendering in `Core2d`, `Core3d`, and `RenderGraph`):

1. **Thread boundary:**
   - `pert_ui::Runtime` and `NativeWindowId` are intentionally `!Send` (`Rc` /
     `RefCell`). They live in a `NonSend` host (`PertUiHost`) on Bevy's main
     thread.
   - `pert_ui_scene::DisplayList` is owned, immutable, `Arc`-backed, and
     `Send + Sync` (asserted at compile time). Extract `Arc<DisplayList>` with
     a monotonic revision counter rather than cloning `DisplayList` each frame.
2. **Rendering & color space:**
   - `pert-ui` blends premultiplied linear RGBA into an 8-bit sRGB target
     (`Rgba8UnormSrgb` / `Bgra8UnormSrgb`) with linear alpha.
   - Caching the rendered UI into a persistent transparent `Rgba8UnormSrgb`
     texture decouples UI paint/render frequency from game FPS (e.g. a static
     HUD at 144 Hz only runs a single fullscreen composite quad), preserves
     exact 8-bit sRGB text contrast and gradient dithering under HDR/MSAA
     cameras, and shares one composite path across CPU and GPU backends.
   - The final composite **must** use premultiplied alpha blending
     (`PREMULTIPLIED_ALPHA_BLENDING`), never straight alpha (which would double-
     multiply and darken text edges).
   - For direct `ViewTarget` drawing (optional path in Phase 3), use Bevy's
     `ViewTarget::get_unsampled_color_attachment()` /
     `out_texture_color_attachment(None)` after tonemapping and before/after
     upscaling; never hardcode `LoadOp::Clear` or `LoadOp::Load`.
   - Standalone apps without a game camera should still spawn a minimal
     `Camera2d` so Bevy's `handle_uncovered_swap_chains` and
     `ViewTarget::needs_present()` run normally.
3. **`wgpu` version gap & submission model (solved in `pert-ui` `ef856002`):**
   - Bevy `0.20.1` uses `wgpu 30`, while `pert-ui-wgpu` currently uses
     `wgpu 31.0.1`. `pert-ui-wgpu` also currently owns `Instance`/`Surface`/
     `Adapter`/`Device`/`Queue` and stores `Rc`/`RefCell` state.
   - Because Bevy batches command buffers across cameras before a single
     `submit`, a shared GPU renderer using `queue.write_buffer` must isolate
     mutable per-view scene/record buffers and call `atlas.mark_drawn` only
     after `RenderGraphSystems::Submit`.
   - Avoid maintaining a separate forked reimplementation of `pert-ui-wgpu`
     inside `pert-ui-bevy`; instead extract a surface-free, `Send + Sync`
     `SceneRenderer` in `pert-ui-wgpu` and decide the `wgpu 30`/`31`
     compatibility policy before Phase 2.
4. **Input ordering, shortcuts & HUD arbitration:**
   - Prefer `bevy_winit::RawWinitWindowEvent` on desktop so motion, button, key,
     and IME events remain strictly in arrival order and retain the unmodified
     key required by `CommandKeyInput` (while filtering synthetic key events
     and preserving `pert-ui`'s modifier reconciliation rules).
   - Always route keyboard input through `Runtime::command_key_input`, not
     `Runtime::key_input`, so shortcuts and held-input bindings work.
   - `Runtime::pointer_input` returns `InputOutcome::Ignored` both over empty
     space and over a visible panel without a click handler. Complete HUD
     arbitration (preventing clicks from falling through panels into the game)
     requires a small host query in `pert-ui-runtime` distinguishing *over UI*,
     *pointer capture*, and *modal* (plus pass-through marking), combined with
     press→drag→release ownership tracking in `pert-ui-bevy`. Done in 0.7.0.
5. **IME, cursor, clipboard & reactive waking:**
   - Bevy 0.20 collapses a same-frame `Window::ime_enabled` `false → true`
     reset and hardcodes a `10×10` physical IME cursor area. Exact native IME
     parity requires either spreading resets across two updates or driving the
     underlying `winit` window via `bevy_winit::WINIT_WINDOWS` on the main
     thread.
   - `pert_ui::Clipboard::read_text` is synchronous while `bevy_clipboard` is
     polled; use a synchronous desktop clipboard adapter (`arboard`) in this
     crate.
   - Do **not** mutate `WinitSettings` every frame to encode
     `application_deadline()` (any `UpdateMode` change forces an immediate
     redraw in `bevy_winit`). Wire `HostIntegration::set_wake_delivery` to
     `EventLoopProxyWrapper::send_event(WinitUserEvent::WakeUp)` and wake for
     future deadlines via a timer that sends `WakeUp`.
6. **Captures, multi-window & shutdown:**
   - Serve `pert-ui` UI-only captures synchronously via
     `CpuRenderer::serve_captures` (avoiding stale crops from async GPU
     readbacks and remembering that `capture_scene` clears `needs_paint`). Use
     Bevy's screenshot API for combined game+HUD screenshots.
   - Run `Runtime::shutdown()` and drain `HostIntegration::take_shutdown_errors`
     on `AppExit` (and on drop as a fallback).
   - Multi-window detach/redock and close admission require disabling
     `WindowPlugin::close_when_requested` for UI-owned windows and tracking
     Bevy's async window creation across updates.

---

## Upfront decisions before Phase 2

Both are settled in `pert-ui` commit `ef856002`: `pert-ui-wgpu` builds against
`wgpu` 30 and 31, and the runtime offers `pointer_hits_ui`, `dispatch_pointer` and
a pass-through marker. This crate uses both.

1. **`wgpu` compatibility policy:**
   - Preferred: test compiling `pert-ui-wgpu`'s extracted `SceneRenderer`
     against both `wgpu 30` and `wgpu 31` (or keep a shared core on `wgpu 30`
     while Bevy 0.20 is the target).
   - Rejected: duplicating `pert-ui-wgpu`'s 8 specialized rendering modules
     (`geometry`, `retained`, `shapes`, `strokes`, `gradients`, `shadows`,
     `layers`, `textures`) inside `pert-ui-bevy`.
2. **HUD hit-testing contract in `pert-ui-runtime`:**
   - Add a small public host query and pass-through marker so games can cleanly
     distinguish *pointer over opaque UI*, *active pointer capture*, and *modal
     session* without breaking full-window root containers.

---

## Phased implementation roadmap

### Phase 0 — Repository & crate foundations (current milestone)

- [x] Create standalone `pert-ui-bevy` repository (`edition = "2024"`, Rust
      `1.101.0`, strict lints matching `pert-ui`).
- [x] Write this architectural plan under `plans/`.
- [x] Define crate structure, `PertUiPlugin`, `PertUiConfig`,
      `PertUiSystems`, `PertUiHost` (`NonSend`), `PertUiInputState`,
      `PertUiFrame` (`Arc<DisplayList>` + revision), cursor translation, and
      Phase 1 CPU frame rasterizer bridge.
- [x] Verify compilation, Clippy, formatting, and headless unit tests (including
      `DisplayList: Send + Sync`, bounded settle loop, revision gating, and
      plugin registration in a Bevy `App`).

### Phase 1 — End-to-end 2D host prototype (CPU renderer → Bevy texture)

Done: input and viewport bridge, cursor sync, wake delivery and deadline timer,
hidden windows, composite pass and clipboard. HUD arbitration follows the owner that
`dispatch_pointer` reports, and a resting pointer. The first examples, `standalone`
and `hud_3d`, were removed when `farseed` and `cube` covered more. Remaining: IME.

Goal: prove the entire host integration in real desktop windows before touching
`pert-ui-wgpu`.

1. **Input & window bridge:**
   - Consume `RawWinitWindowEvent` in `PreUpdate` (`PertUiSystems::Input`),
     preserving event ordering, motion coalescing, modifier reconciliation,
     `command_key_input`, `text_input`, and focus loss (`clear_focus`).
   - Sync `Viewport::from_physical` from Bevy window physical size & scale.
   - Sync `CursorIcon` → `bevy_window::CursorIcon::System(...)`.
   - Wire desktop clipboard (`arboard`) and `NativeIme` correlation
     (`text_preedit_to` / `text_input_to` + `WINIT_WINDOWS` IME reset/caret
     area).
2. **Scheduling & wakes:**
   - Drive `flush_windows` with monotonic real time (`Instant`), never Bevy
     virtual/paused game time.
   - Wire `set_wake_delivery` to `EventLoopProxyWrapper` (`WinitUserEvent::WakeUp`)
     and add a deadline wake timer for reactive (`WinitSettings::desktop_app`)
     apps without mutating `WinitSettings` each frame.
   - Handle hidden/minimized windows via `service_application` /
     `service_inspection` / `flush_commands`.
3. **Premultiplied composite pass:**
   - Render damaged scenes via `pert_ui::cpu::CpuRenderer` into a persistent
     `Rgba8UnormSrgb` `Image` asset.
   - Add a small Bevy `RenderApp` fullscreen composite pass (ordered in
     `RenderGraph` after `camera_driver` or per-camera after `PostProcess`)
     using `PREMULTIPLIED_ALPHA_BLENDING` so text edges and translucent layers
     composite accurately over both standalone backgrounds and 3D scenes.
4. **Examples & verification:**
   - `examples/standalone`: minimal `Camera2d` + interactive `pert-ui` widgets
     (buttons, text fields, scroll area, tabs, theme switching).
   - `examples/hud_3d`: rotating 3D scene with transparent `pert-ui` HUD
     overlay and verified input arbitration.

### Phase 2 — Reusable GPU core in `pert-ui` (`pert-ui-wgpu` + `pert-ui-runtime`)

Done in the sibling `pert-ui` repository, commit `ef856002` (zero Bevy
dependencies):

1. Extract a surface-free, `Send + Sync` `SceneRenderer` in `pert-ui-wgpu`
   accepting caller-owned `device`, `queue`, `CommandEncoder`, target
   `TextureView`, `TextureFormat`, `LoadOp`, and viewport shift (`TargetPlacement`).
2. Isolate mutable per-target vertex/storage/gradient/atlas buffers so multiple
   views can prepare before a single deferred `queue.submit`, and expose
   post-submit `mark_drawn`.
3. Resolve `wgpu 30` compatibility for `SceneRenderer` while keeping all native
   and web parity tests passing.
4. Add the HUD input arbitration query + pass-through marker (and optional
   host-level transparent root clear policy) in `pert-ui-runtime`.

### Phase 3 — Production GPU rendering in `pert-ui-bevy`

Done: 1 and 3, and of 4 the resize and CPU/GPU parity (tests that need a GPU).
`PertUiGpuPresenter` serves any number of hosts, such as Farseed's deck. Verified
on Linux with an Intel UHD 770, natively and in Chrome 159 with WebGPU. WebGL 2 is
deliberately not supported, since it lacks the storage buffers that
`pert-ui-wgpu` needs. In a browser the pipelines are built asynchronously.

Median time for a changed scene of Farseed in a release build, on that GPU and an
i9-12900. The CPU column blocks the main thread. The GPU columns are the added
time of an app update, and that including the wait for the GPU to finish.

| Texture | CPU | GPU, update | GPU, finished |
|---|---|---|---|
| Window, 1280 × 800 | 19 ms | 0.2–0.4 ms | 2–3 ms |
| Window, 1920 × 1080 | 22–24 ms | 0.4–0.5 ms | 3 ms |
| Window, 3840 × 2160 | 81–89 ms | 0.5–0.8 ms | 8 ms |
| Deck, 1180 × 300 | 15 ms | 0.7–0.9 ms | 3 ms |
| Deck, 2360 × 600 | 56 ms | 0.5–0.7 ms | 5 ms |

1. Replace Phase 1 CPU rasterization with `SceneRenderer` drawing damaged
   scenes into the persistent `Rgba8UnormSrgb` UI texture inside `RenderApp`,
   keeping CPU rendering available behind a feature/config fallback.
2. Add optional direct `ViewTarget` rendering (via
   `ViewTarget::get_unsampled_color_attachment()`) for standalone reactive apps,
   handling sub-viewport offsets and HDR layer budgets accurately.
3. Handle Bevy render-device recovery (`RenderStartup`) by rebuilding GPU
   caches and re-rendering the retained `Arc<DisplayList>` without requiring a
   UI invalidation.
4. Verify: static HUD zero re-prep cost, HDR + MSAA + bloom camera isolation,
   multi-camera non-duplication, DPI/fractional scale resize, and CPU/GPU
   visual parity.

#### External images in the window overlay

Implemented in 0.8.0 with pert-ui 0.3.213. The host retains image handles in
`PertUiExternalTextures`. Extraction copies asset IDs, refresh policies and
content revisions. The GPU renderer reports the dependencies of each prepared
scene through `referenced_external_textures()`. Scenes without references
keep their early pass, including the cube and Farseed's bridge.

Scenes with references encode after `camera_driver` and before the composite
in `PendingCommandBuffers`. Tokens are acknowledged after submission.
A source update can therefore refresh the UI texture without advancing the UI
paint revision. CPU presentation uses a black substitute. The preview example
also demonstrates resize and switching to on-demand refresh while paused.
Only the primary target pauses when its window is hidden. Removing the
registry clears extracted sources. A failed late pass waits for a change to
the scene, target, binding or content revision. Chaining two late passes
is unsupported because there is no ordering between their outputs.

A local probe on an Intel UHD 770 (Linux, Vulkan, development build) timed
100 app updates per mode after 10 warmups, waiting for the GPU each time.
It drew one image over a full UI target with a small opaque mark, without a
camera or window presentation. In two runs the median increase over cached
updates was 0.74–0.78 ms at 1280 × 800 and 4.47–4.79 ms at 3840 × 2160.
Real panels also pay for their camera, UI complexity and final composition.

Farseed's About window could replace its moving camera viewport and
sub-view projection with an image sized to the opening. Its crawl would
then require a full overlay pass per frame and a separate CPU fallback to
keep the text readable. The existing example retains its viewport.

### Phase 4 — Complete desktop host features

1. **Multi-window detach/redock:** map `NativeWindowId` ↔ Bevy `Window`
   entities with an async state machine around `prepare_detach` /
   `commit_detach` / `redock` / `Retitle`.
2. **Close admission:** coordinate `WindowCloseRequested` with
   `Runtime::request_close` when `close_when_requested` is disabled.
3. **Captures:** integrate `CpuRenderer::serve_captures` without losing
   visible presentation damage (`needs_paint`).
4. **Diagnostics & ergonomics:** non-panicking error reporting resource/events,
   typed ECS↔`Signal` synchronization helpers (one-way projections + action
   queues).

### The cube that edits itself

`examples/cube` puts four panels on the sides of a cube, whose shape, color, motion
and surface they edit. They are one `PertUiHost` in one texture. A ray is tested
against the same bent grid as the mesh, so controls are hit where they are seen, and
a drag is followed on the cube as it was at the press. The keyboard does not reach
the panels. Their own theme follows the color of the cube.
The HUD uses the dial and readout from `pert-ui-extras` 0.3.219 for frame rate
and frame time. Only the needle interpolates between readings.

### Farseed, the showcase demo

`examples/farseed` shows what `pert-ui` and Bevy do together: every number is a
star system, generated from it alone. It draws on the feel of 1980s space
trading games, but on no names, texts or designs from one.

- [x] Planet view: chart, system record, dials that reshape the world, elevation
      profile, orbit camera driven by `pert-ui` input, own theme, *1984* look and
      `?seed=` links in the browser.
- [x] Galaxy view: all million systems on a map to pan and zoom, search by name
      or number, jump range, and a route that need not be the shortest.
- [x] Market view: prices that follow economy and day, a sortable table with
      trends, comparison with the destination from the galaxy view, and a hold.
      Thirty goods under six headings that fold. The price history uses fitted
      plot gutters from `pert-ui-extras` 0.3.219.
- [x] Own typefaces: Michroma, Chakra Petch and Share Tech Mono, built in.
- [x] Ship view: a drawing that follows the equipment, four kinds of equipment
      in four marks, and a rank from new systems and profit.
- [x] About page: a text painted once by a second `PertUiHost` into a texture of
      its own, which rolls away in a movable, resizable window with versions and
      links. A second camera draws it in the window's opening.
- [x] Flight view: elliptical scanner, compass, live gauges, labels that follow a
      station and the moons, an autopilot, and jumps along the course of the galaxy
      view through a tunnel of stars. It repaints nearly every frame, from one
      signal and without layout. In a debug build on an Intel UHD 770, it kept
      the 100 frames a second of the display; a jump costs one frame of about
      220 ms, which builds the other world.
- [x] Bridge: an interactive UI on a curved, half transparent deck in the 3D
      scene, with gauges at its ends. A second
      `PertUiHost` is painted into a texture. A component of the first host
      turns pointer places into places on the deck, so arbitration, capture and
      focus stay with `pert-ui`. Tab and typed text do not reach the deck.

### Browser demos

Done: the library builds for `wasm32-unknown-unknown`, and `apps/web-demos` runs
the examples in a browser through WebGPU with a continuous event loop.

Not done: waking a reactive app for deadlines (`setTimeout`), the browser
clipboard, `Cmd` shortcuts on macOS, touch and IME. `pert-ui-web` in the sibling
repository solves all but the first for its own host, but keeps the code private.
