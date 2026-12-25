# Bevy 0.20 best practices

Bevy guidance for work in this crate. API names and behavior were checked
against the Bevy `0.20.1` sources; recheck them when upgrading, since Bevy
changes APIs between minor versions. The sources are the reference:
`~/.cargo/registry/src/*/bevy_*-0.20.1/`. Older tutorials often use names that no
longer exist.

## Dependencies and features

- Depend on individual `bevy_*` crates with `default-features = false`, not the
  `bevy` umbrella crate, so host applications choose their own feature set.
- Keep all `bevy_*` crates on the same version, and `winit` on the version
  `bevy_winit` uses; otherwise its event types do not match.
- Make heavy crates (`bevy_render`, `bevy_winit`) optional, and gate their
  imports, systems and parameters on the same feature.

## Plugins

- `Plugin::build` runs immediately when the plugin is added. Do not assume other
  plugins have been added yet; work that depends on them, such as the renderer,
  belongs in `finish`, which runs once every plugin is `ready`.
- Add no other plugins implicitly. Document the ones the host must supply.
- Handle an absent `RenderApp` (`get_sub_app_mut`) so headless apps still work.
- Expose public `SystemSet`s so users can order against the plugin without naming
  its private systems.

## Schedules and ordering

- Main schedule order is `First`, `PreUpdate`, `RunFixedMainLoop`, `Update`,
  `PostUpdate`, `Last`. Take in input in `PreUpdate`, leave `Update` to the game,
  and produce output in `PostUpdate`.
- Systems without an explicit order may run in any order or in parallel. State
  every real dependency with `.chain()`, `.before()` or `.after()`, including
  against Bevy's own sets such as `AssetEventSystems`. An order against a set
  has no effect in another schedule than the one the set runs in.
- Systems writing `Assets<T>` in `PostUpdate` should run
  `.before(AssetEventSystems)`; otherwise the change event can be sent a frame
  late. `Assets<T>` is exempt from ambiguity checks, so Bevy will not warn.
- Ambiguity detection is off by default. Enable it through
  `ScheduleBuildSettings` when investigating ordering problems.
- `FixedUpdate` runs zero to many times per frame. Do not drive UI from it.

## System parameters

- Errors returned from a system reach `FallbackErrorHandler`, which panics by
  default unless the error carries a lower severity. Record expected failures in
  `PertUiDiagnostics` instead of returning them.
- A missing `Res`, `ResMut` or `NonSend` is a validation error, not a skip. Use
  `Option<Res<T>>` to handle absence, or `If<Res<T>>` to skip the system.
- `Single` skips the system unless exactly one entity matches, and `Populated`
  skips it when none do. Use a plain `Query` if the system must still run, for
  example to drain messages.
- Keep access narrow: a `ResMut` that is only read blocks parallelism.
- A system with a `NonSend` parameter is pinned to the main thread. Keep those
  few and move `Send` work out of them.
- Prefer run conditions (`resource_exists`, `resource_changed`, `on_message`) over
  early returns when they express the whole condition.

## Change detection

- Mutably dereferencing `ResMut` or `Mut` marks the value changed even if the new
  value is equal. Use `set_if_neq`, or compare before writing, for values that
  others observe, such as window components.
- `Assets::get_mut` queues a `Modified` event once the asset is mutably
  dereferenced, which triggers a new GPU upload. Only write when content changed.

## Messages and events

- `Message` with `MessageReader`/`MessageWriter` is buffered and polled. `Event`
  with observers (`On<E>`) is pushed immediately. Use messages for ordered input
  streams.
- Messages live for two updates. A reader that does not run in that window loses
  them, so be careful with run conditions on systems that read input.
- Read or `clear()` the reader even when ignoring input, or old messages are
  processed later.
- `RawWinitWindowEvent` is registered by `WinitPlugin`; headless tests must call
  `add_message` themselves. A `MessageReader` for an unregistered type fails
  validation. `PopulatedMessageReader` skips the system when there is nothing to
  read.

## Render world

- Extraction is a synchronization point: keep `ExtractSchedule` short, and
  extract cheap `Send + Sync` handles such as an `Arc` plus revision.
- Create GPU resources in `RenderStartup`. It can run again, on a world that is
  not fresh, whenever a new `RenderDevice` is acquired, so initialization must
  replace old state and not merely insert it once.
- Prepare in the matching `RenderSystems` set: resources in `PrepareResources`,
  bind groups in `PrepareBindGroups`.
- Rendering is schedule-based: use systems ordered in `Core2d`, `Core3d` or
  `RenderGraph`. Do not follow older guides built on render graph nodes.
- Systems directly in `RenderGraph` can push encoders to `PendingCommandBuffers`.
  `RenderContext` is deferred, and that schedule's weakly chained sets insert no
  sync point before submission.
- To draw over a window after its cameras, use a camera's
  `ViewTarget::out_texture_color_attachment(None)`, which loads existing pixels.
- Pipelines wait for asynchronously loaded shaders. In a reactive app, wake the
  event loop while a pass is not ready, or it stays missing until the next event.
- Command buffers are submitted together in `RenderGraphSystems::Submit`. Data
  written with `queue.write_buffer` for several views must use separate buffers
  or ranges.
- Choose `RenderAssetUsages` deliberately. An image rewritten from the CPU needs
  `MAIN_WORLD | RENDER_WORLD`.

## Windowing and waking

- `WinitSettings::game()` updates continuously while focused;
  `desktop_app()` is reactive and waits up to 5 s focused and 60 s unfocused. Test
  both: missing wakes are hidden in continuous mode.
- Wake a reactive app from outside with
  `EventLoopProxyWrapper` and `WinitUserEvent::WakeUp`.
- The host application owns `WinitSettings`. Do not change it every frame; a mode
  change forces a redraw.
- `WINIT_WINDOWS` is a main-thread thread-local. Systems using it need a `NonSend`
  parameter or `NonSendMarker`.

## Testing

- Build a minimal `App` with only the plugins and resources needed, spawn a
  synthetic `Window` with `PrimaryWindow`, and call `app.update()`.
- Assert on resources and components after a known number of updates, never after
  sleeping.
- Cover the idle case: a second update without changes must do no work.
