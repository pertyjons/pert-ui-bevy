# Project instructions for pert-ui-bevy

## Scope and routing

These instructions apply throughout this repository; user instructions take
precedence. Code, comments, documentation and commit messages are in English;
respond to the user in their language. This file is the single authoritative
instruction file; `CLAUDE.md` and `GEMINI.md` only contain `@AGENTS.md`. Put
instructions here, never there.

This crate is a Bevy 0.20 plugin hosting the `pert-ui` GUI engine, for
standalone UI applications and 2D/3D game HUD overlays. Bevy owns windows, the
event loop and presentation; `pert-ui` owns UI state, layout, text, focus and
input routing. It is an early, unpublished scaffold: do not describe planned
behavior, platforms or performance targets as working.

Read the governing document before changing an area:

| Area | Read first |
|---|---|
| Systems, schedules, plugin wiring, assets, render world, waking | [docs/bevy-best-practices.md](docs/bevy-best-practices.md) |
| Architecture, verified Bevy/`pert-ui` constraints, roadmap | [plans/bevy-0.20-plugin-plan.md](plans/bevy-0.20-plugin-plan.md) |
| `crates/pert-ui-bevy-3d` | [plans/solid-3d-plan.md](plans/solid-3d-plan.md) |
| Plan index and status | [plans/README.md](plans/README.md) |
| `pert-ui` host contract and engine rules | `AGENTS.md` in the `pert-ui` repository, which routes to its own docs |

## The pert-ui repository

The build takes `pert-ui` from `main` of <https://github.com/pertyjons/pert-ui>, at the
commit in `Cargo.lock`. That is a separate repository with its own rules, usually
checked out at `../pert-ui`, which the build does not read:

- Work here does not authorize changes there. If a capability is missing,
  verify that in its code, then report it.
- Use only its public API, and never introduce Bevy types into it.
- Move to its latest commit with `cargo update pert-ui`, here and in `apps/web-demos`.
  The page is built from the commit in `apps/web-demos/Cargo.lock`.
- To try changes there that are not pushed, add a `[patch]` for its URL with paths to
  `../pert-ui/crates/*`, and never commit it.

## Architecture

Per-frame data flow, wired in `src/plugin.rs`:

1. `PreUpdate`: `SyncViewport`, then `Input`. The primary window's physical size
   and scale reach the runtime first, then `RawWinitWindowEvent`s are forwarded
   in arrival order (`src/input.rs`, `winit_bridge`).
2. `PostUpdate`: `Flush`, `Render`, `SyncWindowState`. `PertUiHost::tick_now`
   paints into `PertUiLatestFrame`, `PertUiGpuPresenter` sends that to the render
   world, or `PertUiCpuPresenter` rasterizes it into the `PertUiTexture` image, and the cursor icon is synced to the window. After
   `Flush`, the next UI deadline goes to the wake thread (`src/wake.rs`).
3. `Last`: runtime shutdown on `AppExit`, with `Drop` as the fallback.
4. `RenderApp`: `src/gpu/scenes.rs` (feature `gpu`) draws new scenes into their
   textures before any camera, except scenes referencing external images.
   Those draw after `camera_driver` in Bevy's pending command buffers, before
   the final composite. `src/present.rs` (feature `present`) blits the texture onto the
   primary window's camera output, once per frame after `camera_driver`.

Only the primary window is handled, and it needs a camera, since Bevy presents
nothing without one. IME integration is missing.

`apps/web-demos` is a separate, unpublished package that compiles the files in
`examples/` for a browser. Keep demo code in `examples/`, so that both platforms
run the same demos, and page-specific code in that package. On `wasm32` the
library has no wake thread and no clipboard. Browsers must offer WebGPU: WebGL 2 is
deliberately not supported, so report it as an error and add no workaround.

`crates/pert-ui-bevy-3d` is an unpublished experiment in the same workspace: the
interface as solid entities instead of a texture. It owns its own `PertUiHost` in
`SolidUi`, since its pointer comes from rays and its size not from the window. Only
public API of this crate and `pert-ui` is used there. `sync.rs` turns a new
revision into entities, `tree.rs` guesses the component behind each command,
`stack.rs` gives heights, `material.rs` and `solid.wesl` draw, `pointer.rs` takes
rays back to the plane, and `input.rs`, `touch.rs` and `keyboard.rs` pass on what a window
with a `SolidCamera` gets. Its example compiles the panels of `examples/farseed`, so changes
there affect it.

## Invariants

- **Threading:** `pert_ui::Runtime` is `!Send`; reach `PertUiHost` only through
  `NonSend`/`NonSendMut`. The render world only gets the texture's `AssetId`.
  `PertUiFrame` (`Arc<DisplayList>` plus revision) is asserted `Send + Sync` in
  `src/lib.rs`, since the GPU renderer takes it there.
- **Revision gating:** the revision increases only on an actual paint, and
  downstream stages reuse an unchanged revision. External image updates can
  re-encode a prepared scene without repainting. A static UI must cost no repaint
  or upload.
- **Bounded settling:** `paint()` can return `PendingUpdates`; `tick_at` reflushes
  at most `MAX_SETTLE_FLUSHES` times.
- **Clock:** the UI runs on monotonic real time, never Bevy's virtual or pausable
  time. Take `Instant` from `bevy_platform`; the one in `std` panics on `wasm32`.
- **Render device:** Bevy can replace it. Keep the scenes, and rebuild what belongs
  to the old device in `RenderStartup`. Compare textures by Bevy's `TextureId`:
  `wgpu` identities repeat between instances.
- **Color:** the texture is `Rgba8UnormSrgb` with premultiplied alpha. Composite
  it with premultiplied blending, never straight alpha.
- **Composite target:** draw to the camera's `ViewTarget` output, not to
  `ExtractedWindow`; screenshots redirect only the former.
- **Hidden windows:** an occluded, invisible, removed or zero-sized window neither animates nor
  paints, but keeps its damage and still runs application timers.
- **Keyboard:** route keys through `Runtime::command_key_input`, not `key_input`,
  or shortcuts and held-input bindings break. Ignore synthetic key events.
  Restate the held modifiers before every event, since the runtime forgets them.
- **Input time:** flush the runtime at the current time before discrete input, or
  a reactive app sees slow clicks as double-clicks.
- **Window focus:** go through `PertUiHost::set_focused`, never
  `Runtime::clear_focus`, so that the focused control is restored. Only
  `release_focus`, for a press in the game, forgets it.
- **HUD arbitration:** games read `PertUiInputState` in `Update`. Send pointer input
  through `HostIntegration::dispatch_pointer` and use its owner, never
  `InputOutcome`: a panel without a click handler ignores a press but owns it. A
  held button stays with the side it was pressed on, and a press in the game
  releases the UI's focus. The roots of a HUD that fill
  the window need `Element::with_pass_through`, or they claim every click.
- **Errors:** return typed `PertUiBevyError`s; systems record them in
  `PertUiDiagnostics` instead of panicking the host application.

## Rust and data rules

These follow `AGENTS.md` of `pert-ui`, adapted to this crate.

- **Newtypes:** give domain quantities and identities validated types with
  private fields and invariants, not bare integers, floats or tuples. Reuse
  `pert-ui` and Bevy types (`PhysicalExtent`, `Viewport`, `Entity`) before adding
  new ones. Keep physical and logical pixels distinct in types or names.
- **Identities:** keep IDs distinct from indices, labels, display order and
  revisions, so that recreating or reordering something (windows, for example)
  cannot retarget stale events.
- **Typed choices:** prefer an enum to a `bool` or string when a value has named
  meanings, and key per-variant data by variant, never by array position. Match
  exhaustively where the enum allows it, so new variants fail to compile.
- **Validation:** reject invalid external values, including non-finite numbers,
  through `TryFrom` or fallible constructors. Clamp only at documented limits.
- **Errors:** return typed errors (`thiserror`), and never discard a failure
  silently. `let _ =` on a `Result` needs a comment saying why it is safe.
  Fallbacks need defined semantics. No `unwrap`/`expect` in production code. A
  detected bug is reported too, not a panic: a plugin must not crash its host.
- **Unsafe:** `unsafe_code` is denied. Discuss any new `unsafe` boundary with the
  user first, isolate it in its own module, document its safety invariants and
  test it.
- **Ownership:** no global mutable state, implicit background executors or public
  shared mutexes as an ownership model. Share immutable snapshots through `Arc`.
- **API shape:** use `#[must_use]` where dropping a value, handle or builder is a
  mistake, `#[non_exhaustive]` on public enums and errors expected to grow, `Self`
  in impls, and conventional conversion traits.
- **Public structs:** keep fields private behind accessors, and implement the
  common traits that apply (`Clone`, `Eq`, `Hash`, `Default`, `Display`, ...).
- **Features:** keep every feature additive. Enabling one must never remove or
  change a public item, and every combination must build on its platforms.
- **Semver:** Bevy and `pert-ui` types are part of this crate's public API, so a
  breaking upgrade of either is a breaking release here. Before 1.0, that means
  raising the minor version.
- **Cleanup:** use `std::mem::DropGuard` when state must be restored on every
  exit path, instead of repeating the cleanup before each return.
- **Abstractions:** add one only for a demonstrated need. Keep input translation,
  hosting, presentation and plugin wiring in their separate modules.
- **Real-time producers:** callbacks feeding live data must not allocate, lock,
  panic, log, do I/O, wake the event loop or drop heap data. This applies to
  examples too.
- **Toolchain:** stable Rust at the version pinned in `rust-toolchain.toml`, kept
  equal to `rust-version` in `Cargo.toml`. No `RUSTC_BOOTSTRAP`.
- **Structural searches:** use `ast-grep` for structural Rust searches and
  rewrites, `rg` for files and literal text. If `ast-grep` is missing, say so.

## Code, API and documentation

- `Cargo.toml` lints deny `unsafe_code`, missing docs, missing `Debug` impls,
  missing `# Errors`/`# Panics` sections, `unwrap`/`expect` outside tests,
  discarded `#[must_use]` results and more. Never relax them without asking the
  user. A justified local exception uses `#[expect(lint, reason = "...")]`, never
  `#[allow]`, so that it is flagged once it is no longer needed.
- Rustdoc for a public item belongs in the same change: purpose, defaults,
  units, thread restrictions and errors. Never use `#[doc(hidden)]` or `ignore`d
  examples to avoid documenting something; use `no_run` when a window is needed.
- Keep internals `pub(crate)`. Bevy and `pert-ui` types may appear in the public
  API; raw `winit` types stay inside `winit_bridge`.
- Expose each public item through one path only, from the crate root.
- Rustdoc describes current behavior. Design history belongs in `plans/`.
- Test observable behavior and contracts. Do not restate constants or mirror the
  implementation's own logic.
- Tests live in `src/tests.rs` of each crate, or in `tests.rs` beside an example's `main.rs`,
  never inline in production modules. Use
  `PertUiHost::tick_at` with explicit timestamps and `FontSource::none()` or
  the fonts in `examples/assets/fonts`, so tests depend on neither time nor installed fonts.
- When behavior changes, update rustdoc, tests, `README.md` and the plan's
  status together.

## Verification

There is no gate script here, and CI only publishes the web page; run these directly:

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo test host_paints_only_when_damaged    # single test, by name substring
cargo test --example farseed                # the tests of that example; also cube
cargo run --example farseed                 # the showcase; -- 1234 --1984 --bridge, --flight, --galaxy, --market, --ship, --about
cargo test -p pert-ui-bevy-3d               # the 3D crate; the root commands skip it
cargo run -p pert-ui-bevy-3d --example farseed_3d    # Farseed as solid entities; -- --market
cargo run -p pert-ui-bevy-3d --example controls      # ordinary controls and a live camera view
cargo test gpu -- --ignored                 # needs a GPU: device, size, and the picture against the CPU's
cargo run --example preview                 # a camera inside the UI
cargo run --example cube                    # panels on the sides of the cube they edit
PERT_UI_SCREENSHOT=/path/ui.png cargo run --example cube   # save and exit; also farseed
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

| Change | Required checks |
|---|---|
| Markdown only | Links resolve, `git diff --check`, consistency with the code. |
| Ordinary implementation | Format, Clippy, tests, rustdoc. |
| Features, dependencies or `#[cfg]` code | The above plus the reduced feature sets below. |
| `crates/pert-ui-bevy-3d`, or `examples/farseed` | Format, and Clippy, tests and rustdoc with `-p pert-ui-bevy-3d`. |
| `apps/web-demos`, examples or `wasm32` code | The above plus the web checks below, and a look at the demos in a browser. |
| Windowing, input or rendering | The above plus the ignored GPU tests and a run in a real window; headless tests do not establish native behavior. State it when that was not done. |

```bash
cargo clippy --all-targets --no-default-features
cargo clippy --all-targets --no-default-features --features cpu
cargo clippy --all-targets --no-default-features --features gpu
cargo clippy --all-targets --no-default-features --features present
cargo clippy --all-targets --no-default-features --features clipboard
cargo clippy --all-targets --no-default-features --features winit,wayland
cargo clippy --lib --no-default-features --features clipboard,cpu,gpu,present,winit,wayland
cargo test --no-default-features
```

```bash
cargo clippy --manifest-path apps/web-demos/Cargo.toml --target wasm32-unknown-unknown
apps/web-demos/build.sh    # needs the wasm-bindgen command
```

On Linux `winit` needs `wayland` or `x11` as well. The `--lib` run matters: the `bevy` dev-dependency enables extra features in the
other builds, which can hide a missing one. The plugin-level test needs `cpu`, so `--no-default-features` silently skips it.
`Cargo.lock` is gitignored, so dependency resolution can differ between machines. Only
`apps/web-demos/Cargo.lock` is committed, since CI builds the page from it.
`.cargo/config.toml` makes `cargo update` skip versions younger than the
configured age; do not override that without asking the user.

## Working practice

- Preserve unrelated changes, stage only intended paths, and never claim a check
  or platform result you did not verify.
- Never publish the crate without an explicit instruction.
- Fix deviations that are in scope. Report verified out-of-scope findings in your
  reply instead of silently fixing or ignoring them.
