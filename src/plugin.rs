//! Bevy 0.20 [`Plugin`] wiring [`crate::PertUiHost`] into Bevy schedules.

use crate::{
    PertUiConfig, PertUiHost, PertUiInputState, PertUiLatestFrame, PertUiTexture, map_cursor_icon,
};
#[cfg(feature = "winit")]
use bevy_app::Startup;
use bevy_app::{App, AppExit, Last, OnAppExitSystems, Plugin, PostUpdate, PreUpdate};
#[cfg(any(feature = "cpu", feature = "gpu"))]
use bevy_asset::{AssetEventSystems, Assets};
#[cfg(any(feature = "gpu", all(feature = "winit", not(target_arch = "wasm32"))))]
use bevy_ecs::system::NonSend;
use bevy_ecs::{
    change_detection::DetectChangesMut,
    entity::Entity,
    message::MessageReader,
    query::With,
    resource::Resource,
    schedule::{IntoScheduleConfigs, SystemSet},
    system::{Commands, Local, NonSendMut, Query, Res, ResMut},
};
#[cfg(any(feature = "cpu", feature = "gpu"))]
use bevy_image::Image;
use bevy_window::{CursorIcon as BevyCursorIcon, PrimaryWindow, Window, WindowOccluded};
use pert_ui::host::HostIntegration;

#[cfg(feature = "cpu")]
use crate::PertUiCpuPresenter;

#[cfg(feature = "winit")]
use crate::input::winit_bridge::RawInputState;

/// Ordered system sets registered by [`PertUiPlugin`].
///
/// Gameplay systems that want to respect UI input arbitration should run after
/// [`PertUiSystems::Input`] in [`PreUpdate`] (or read [`PertUiInputState`] in
/// [`bevy_app::Update`]).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, SystemSet)]
#[non_exhaustive]
pub enum PertUiSystems {
    /// Drains raw window input and dispatches it into `pert-ui` (`PreUpdate`).
    Input,
    /// Synchronizes Bevy primary window dimensions and scale factor (`PreUpdate`).
    SyncViewport,
    /// Flushes `pert-ui`, paints damaged scenes, and updates [`PertUiLatestFrame`] (`PostUpdate`).
    Flush,
    /// Draws damaged scenes into [`PertUiTexture`] (`PostUpdate`).
    Render,
    /// Synchronizes the resolved cursor icon back to the Bevy window (`PostUpdate`).
    SyncWindowState,
}

/// Non-panicking error record published by [`PertUiPlugin`] systems.
///
/// Host and renderer errors are captured here (and logged via `bevy_log`)
/// instead of panicking the surrounding Bevy application.
#[derive(Clone, Debug, Default, Resource)]
pub struct PertUiDiagnostics {
    last_error: Option<String>,
    error_count: u64,
    shutdown_errors: Vec<String>,
}

impl PertUiDiagnostics {
    /// Most recent runtime, draw, or render error message, if any.
    #[must_use]
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Total count of non-fatal errors observed since startup.
    #[must_use]
    pub const fn error_count(&self) -> u64 {
        self.error_count
    }

    /// Messages of errors reported by the runtime during shutdown.
    #[must_use]
    pub fn shutdown_errors(&self) -> &[String] {
        &self.shutdown_errors
    }

    fn record(&mut self, error: impl std::fmt::Display) {
        let message = error.to_string();
        bevy_log::error!("pert-ui-bevy: {message}");
        self.count(message);
    }

    /// Records an error that has been logged already.
    pub(crate) fn count(&mut self, message: String) {
        self.last_error = Some(message);
        self.error_count = self.error_count.saturating_add(1);
    }
}

#[derive(Clone, Copy, Debug, Resource)]
struct PluginRuntimeOptions {
    sync_cursor_icon: bool,
    #[cfg(all(
        feature = "gpu",
        any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos",
            target_arch = "wasm32"
        )
    ))]
    renderer: crate::UiRenderer,
    #[cfg(feature = "present")]
    present_to_window: bool,
}

/// Bevy 0.20 plugin that hosts a [`PertUiHost`] on Bevy's main thread.
///
/// It adds no other plugins. `DefaultPlugins` contains everything it can use:
///
/// - `WindowPlugin` and `WinitPlugin` for a window, input and waking.
/// - `AssetPlugin` and `ImagePlugin` for [`PertUiTexture`].
/// - `RenderPlugin` and `CorePipelinePlugin` to draw over the window.
///
/// Without some of them the matching part does nothing, so the plugin also runs
/// headless. `RenderPlugin` without `CorePipelinePlugin` is reported in
/// [`PertUiDiagnostics`], unless window presentation is disabled.
///
/// On `wasm32` there is no thread to wait for UI deadlines, so animations and
/// timers advance only when Bevy updates. Use a continuous
/// `bevy_winit::WinitSettings`, such as `WinitSettings::game()`, there.
pub struct PertUiPlugin {
    config: std::sync::Mutex<Option<PertUiConfig>>,
}

impl std::fmt::Debug for PertUiPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PertUiPlugin").finish_non_exhaustive()
    }
}

impl Default for PertUiPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl PertUiPlugin {
    /// Creates a plugin with [`PertUiConfig::default`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(PertUiConfig::default())
    }

    /// Creates a plugin using an explicit [`PertUiConfig`].
    #[must_use]
    pub fn with_config(config: PertUiConfig) -> Self {
        Self {
            config: std::sync::Mutex::new(Some(config)),
        }
    }
}

impl Plugin for PertUiPlugin {
    fn build(&self, app: &mut App) {
        // Bevy builds a plugin instance once, so the slot is always filled here.
        // Poisoning is harmless: the slot is only ever taken as a whole.
        let PertUiConfig {
            font_source,
            background,
            sync_cursor_icon,
            renderer,
            present_to_window,
        } = self
            .config
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .unwrap_or_default();

        let mut host = PertUiHost::new(font_source);
        let mut diagnostics = PertUiDiagnostics::default();
        if let Err(err) = host.apply_background(background) {
            diagnostics.record(err);
        }
        #[cfg(all(feature = "clipboard", not(target_arch = "wasm32")))]
        if let Err(err) = host
            .runtime_mut()
            .set_clipboard(crate::clipboard::DesktopClipboard::default())
        {
            diagnostics.record(err);
        }

        #[cfg(not(any(feature = "cpu", feature = "gpu")))]
        let _ = renderer;
        #[cfg(not(feature = "present"))]
        let _ = present_to_window;

        app.insert_non_send(host)
            .init_resource::<PertUiInputState>()
            .init_resource::<PertUiLatestFrame>()
            .init_resource::<crate::PertUiExternalTextures>()
            .init_resource::<PertUiTexture>()
            .insert_resource(diagnostics)
            .insert_resource(PluginRuntimeOptions {
                sync_cursor_icon,
                #[cfg(all(
                    feature = "gpu",
                    any(
                        target_os = "linux",
                        target_os = "windows",
                        target_os = "macos",
                        target_arch = "wasm32"
                    )
                ))]
                renderer,
                #[cfg(feature = "present")]
                present_to_window,
            })
            // Headless apps lack the plugins that register these.
            .add_message::<AppExit>()
            .add_message::<WindowOccluded>();

        #[cfg(feature = "cpu")]
        if renderer != crate::UiRenderer::Disabled {
            app.insert_non_send(PertUiCpuPresenter::new());
        }

        #[cfg(feature = "winit")]
        {
            app.add_message::<bevy_winit::RawWinitWindowEvent>();
            app.insert_non_send(RawInputState::default());
            app.add_systems(Startup, install_winit_wake_delivery);
            #[cfg(not(target_arch = "wasm32"))]
            app.add_systems(
                PostUpdate,
                // Rasterizing first could make a new deadline look overdue.
                schedule_deadline_wake
                    .after(PertUiSystems::Flush)
                    .before(PertUiSystems::Render),
            );
            app.add_systems(
                PreUpdate,
                forward_raw_winit_input.in_set(PertUiSystems::Input),
            );
        }

        app.configure_sets(
            PreUpdate,
            (PertUiSystems::SyncViewport, PertUiSystems::Input).chain(),
        )
        .configure_sets(
            PostUpdate,
            (
                PertUiSystems::Flush,
                PertUiSystems::Render,
                PertUiSystems::SyncWindowState,
            )
                .chain(),
        )
        .add_systems(
            PreUpdate,
            sync_primary_viewport.in_set(PertUiSystems::SyncViewport),
        )
        .add_systems(PostUpdate, flush_and_paint.in_set(PertUiSystems::Flush))
        .add_systems(
            PostUpdate,
            sync_cursor_icon_system.in_set(PertUiSystems::SyncWindowState),
        )
        // The app does not update again after an exit written in `Last`.
        .add_systems(Last, shutdown_on_app_exit.in_set(OnAppExitSystems));

        #[cfg(any(feature = "cpu", feature = "gpu"))]
        if renderer != crate::UiRenderer::Disabled {
            // Write the image before Bevy publishes asset changes, or the new
            // texture reaches the renderer one update late.
            app.configure_sets(PostUpdate, PertUiSystems::Render.before(AssetEventSystems));
            #[cfg(feature = "gpu")]
            app.add_systems(PostUpdate, draw_with_gpu.in_set(PertUiSystems::Render));
            #[cfg(feature = "cpu")]
            app.add_systems(PostUpdate, draw_with_cpu.in_set(PertUiSystems::Render));
        }
        #[cfg(all(
            feature = "gpu",
            any(
                target_os = "linux",
                target_os = "windows",
                target_os = "macos",
                target_arch = "wasm32"
            )
        ))]
        if renderer == crate::UiRenderer::Automatic {
            app.init_resource::<GpuChoice>()
                .add_systems(bevy_app::PreStartup, choose_gpu);
            #[cfg(target_arch = "wasm32")]
            app.add_systems(PreUpdate, choose_gpu);
        }
    }

    // The render sub-app may be added after this plugin, so extend it here.
    #[cfg(any(
        feature = "present",
        all(
            feature = "gpu",
            any(
                target_os = "linux",
                target_os = "windows",
                target_os = "macos",
                target_arch = "wasm32"
            )
        )
    ))]
    fn finish(&self, app: &mut App) {
        #[cfg(all(
            feature = "gpu",
            any(
                target_os = "linux",
                target_os = "windows",
                target_os = "macos",
                target_arch = "wasm32"
            )
        ))]
        if app.world().resource::<PluginRuntimeOptions>().renderer == crate::UiRenderer::Automatic
            && let Some(render_app) = app.get_sub_app_mut(bevy_render::RenderApp)
        {
            crate::gpu::scenes::add_scene_drawing(render_app);
        }
        #[cfg(feature = "present")]
        add_window_presentation(app);
    }
}

#[cfg(feature = "present")]
fn add_window_presentation(app: &mut App) {
    if !app
        .world()
        .resource::<PluginRuntimeOptions>()
        .present_to_window
    {
        return;
    }
    if app.get_sub_app(bevy_render::RenderApp).is_none() {
        return;
    }
    if !app.is_plugin_added::<bevy_core_pipeline::blit::BlitPlugin>() {
        app.world_mut()
            .resource_mut::<PertUiDiagnostics>()
            .record("drawing over the window requires CorePipelinePlugin");
        return;
    }
    #[cfg(feature = "winit")]
    let proxy = app
        .world()
        .get_resource::<bevy_winit::EventLoopProxyWrapper>()
        .map(|proxy| (**proxy).clone());
    let Some(render_app) = app.get_sub_app_mut(bevy_render::RenderApp) else {
        return;
    };
    crate::present::add_composite_pass(render_app);
    #[cfg(feature = "winit")]
    if let Some(proxy) = proxy {
        crate::present::set_render_wake(render_app, proxy);
    }
}

#[cfg(feature = "winit")]
fn install_winit_wake_delivery(
    host: NonSendMut<PertUiHost>,
    proxy: Option<Res<bevy_winit::EventLoopProxyWrapper>>,
    #[cfg(not(target_arch = "wasm32"))] mut commands: Commands,
    #[cfg(not(target_arch = "wasm32"))] mut diagnostics: ResMut<PertUiDiagnostics>,
) {
    let Some(proxy) = proxy else {
        return;
    };
    let proxy = (*proxy).clone();
    let wake = move || proxy.send_event(bevy_winit::WinitUserEvent::WakeUp).is_ok();
    #[cfg(target_arch = "wasm32")]
    host.runtime().set_wake_delivery(wake);
    #[cfg(not(target_arch = "wasm32"))]
    host.runtime().set_wake_delivery(wake.clone());
    #[cfg(not(target_arch = "wasm32"))]
    match crate::wake::DeadlineWaker::new(wake) {
        Ok(waker) => commands.insert_resource(waker),
        Err(err) => diagnostics.record(format_args!("cannot start the wake thread: {err}")),
    }
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
fn schedule_deadline_wake(
    host: NonSend<PertUiHost>,
    waker: Option<ResMut<crate::wake::DeadlineWaker>>,
) {
    if let Some(mut waker) = waker {
        waker.schedule(host.next_wake(), std::time::Instant::now());
    }
}

#[cfg(feature = "winit")]
fn forward_raw_winit_input(
    mut host: NonSendMut<PertUiHost>,
    mut raw_state: NonSendMut<RawInputState>,
    mut events: MessageReader<bevy_winit::RawWinitWindowEvent>,
    mut input_state: ResMut<PertUiInputState>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    primary: Query<Entity, With<PrimaryWindow>>,
) {
    if host.is_shut_down() {
        events.clear();
        return;
    }
    let Some(primary) = primary.iter().next() else {
        // Other windows do not show this UI, so their input is not for it.
        events.clear();
        let cursor_icon = input_state.cursor_icon;
        input_state.set_if_neq(PertUiInputState {
            cursor_icon,
            ..PertUiInputState::default()
        });
        return;
    };
    raw_state.select_window(primary);
    let mut summary = crate::input::winit_bridge::DispatchSummary::default();

    for raw in events.read() {
        let matches_primary = bevy_winit::WINIT_WINDOWS
            .with_borrow(|windows| windows.get_window_entity(raw.window_id) == Some(primary));
        if !matches_primary {
            continue;
        }
        match raw_state.forward(&mut host, &raw.event) {
            Ok(event) => summary.add(event),
            Err(err) => {
                diagnostics.record(err);
                raw_state.cancel();
                if let Err(err) = host.runtime_mut().cancel_input() {
                    diagnostics.record(err);
                }
            }
        }
    }

    let cursor_icon = input_state.cursor_icon;
    input_state.set_if_neq(PertUiInputState {
        wants_pointer: raw_state.wants_pointer(&host, summary),
        wants_keyboard: summary.key_handled || host.runtime().focused().is_some(),
        text_input_active: host.runtime().text_input_state().is_some(),
        cursor_icon,
    });
}

/// Primary window last seen by [`sync_primary_viewport`].
#[derive(Default)]
struct SeenPrimaryWindow {
    entity: Option<Entity>,
    occluded: bool,
}

fn sync_primary_viewport(
    mut host: NonSendMut<PertUiHost>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut occlusion: MessageReader<WindowOccluded>,
    mut seen: Local<SeenPrimaryWindow>,
) {
    let current = windows.iter().next();
    let entity = current.map(|(entity, _)| entity);
    if seen.entity != entity {
        // Hiding ends the input held in the old window, and the UI stays hidden
        // until there is a new one.
        if seen.entity.is_some()
            && let Err(err) = host.set_occluded(true)
        {
            diagnostics.record(err);
        }
        *seen = SeenPrimaryWindow {
            entity,
            occluded: false,
        };
    }
    let Some((entity, window)) = current else {
        occlusion.clear();
        return;
    };
    let latest = occlusion.read().filter(|change| change.window == entity);
    if let Some(change) = latest.last() {
        seen.occluded = change.occluded;
    }
    if !host.is_visible() {
        host.set_focused(window.focused);
    }
    if let Err(err) = host.set_occluded(seen.occluded || !window.visible) {
        diagnostics.record(err);
    }
    if let Err(err) = host.sync_viewport(
        window.physical_width(),
        window.physical_height(),
        f64::from(window.scale_factor()),
    ) {
        diagnostics.record(err);
    }
}

fn flush_and_paint(
    mut host: NonSendMut<PertUiHost>,
    mut latest: ResMut<PertUiLatestFrame>,
    mut input_state: ResMut<PertUiInputState>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
) {
    match host.tick_now() {
        Ok(Some(frame)) => {
            latest.frame = Some(frame);
        }
        Ok(None) => {}
        Err(err) => {
            diagnostics.record(err);
        }
    }
    let wants_pointer = input_state.wants_pointer;
    input_state.set_if_neq(PertUiInputState {
        wants_pointer,
        wants_keyboard: host.runtime().focused().is_some(),
        text_input_active: host.runtime().text_input_state().is_some(),
        cursor_icon: host.runtime().cursor_icon(),
    });
}

#[cfg(all(
    feature = "gpu",
    any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_arch = "wasm32"
    )
))]
#[derive(Default, Resource)]
enum GpuChoice {
    #[default]
    Unstarted,
    Building(crate::gpu::scenes::Building),
    Made,
}

/// Draws with the GPU from now on, if the render device can.
#[cfg(all(
    feature = "gpu",
    any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_arch = "wasm32"
    )
))]
fn choose_gpu(
    device: Option<Res<bevy_render::renderer::RenderDevice>>,
    mut choice: ResMut<GpuChoice>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    mut commands: Commands,
) {
    if matches!(*choice, GpuChoice::Unstarted) {
        let Some(device) = device else {
            return;
        };
        *choice = GpuChoice::Building(crate::gpu::scenes::Building::start(&device));
    }
    let GpuChoice::Building(building) = &*choice else {
        return;
    };
    match building.take() {
        None => return,
        Some(Ok(shared)) => {
            bevy_log::info!("pert-ui-bevy: the GPU draws the UI");
            commands.insert_resource(crate::PertUiGpuPresenter::new(shared));
        }
        Some(Err(err)) if cfg!(target_arch = "wasm32") => diagnostics.record(format_args!(
            "drawing the UI with the GPU requires WebGPU; WebGL 2 is not supported: {err}"
        )),
        Some(Err(err)) => bevy_log::warn!("pert-ui-bevy: the GPU cannot draw the UI: {err}"),
    }
    *choice = GpuChoice::Made;
}

#[cfg(feature = "gpu")]
fn draw_with_gpu(
    host: NonSend<PertUiHost>,
    latest: Res<PertUiLatestFrame>,
    mut texture: ResMut<PertUiTexture>,
    gpu: Option<ResMut<crate::PertUiGpuPresenter>>,
    images: Option<ResMut<Assets<Image>>>,
) {
    let Some(mut gpu) = gpu else { return };
    if let (Some(frame), Some(mut images)) = (latest.frame.as_ref(), images) {
        gpu.sync_frame(frame, &mut texture, &mut images);
    }
    gpu.hidden_primary = if host.is_visible() {
        None
    } else {
        texture.image().map(bevy_asset::Handle::id)
    };
}

/// Draws unless the GPU does.
#[cfg(feature = "cpu")]
fn draw_with_cpu(
    latest: Res<PertUiLatestFrame>,
    mut texture: ResMut<PertUiTexture>,
    #[cfg(feature = "gpu")] gpu: Option<Res<crate::PertUiGpuPresenter>>,
    mut cpu: NonSendMut<PertUiCpuPresenter>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    images: Option<ResMut<Assets<Image>>>,
) {
    #[cfg(feature = "gpu")]
    if gpu.is_some() {
        return;
    }
    if let (Some(frame), Some(mut images)) = (latest.frame.as_ref(), images)
        && let Err(err) = cpu.sync_frame(frame, &mut texture, &mut images)
    {
        diagnostics.record(err);
    }
}

fn sync_cursor_icon_system(
    options: Res<PluginRuntimeOptions>,
    input_state: Res<PertUiInputState>,
    mut commands: Commands,
    mut windows: Query<(Entity, Option<&mut BevyCursorIcon>), With<PrimaryWindow>>,
) {
    if !options.sync_cursor_icon {
        return;
    }
    let Some((entity, existing)) = windows.iter_mut().next() else {
        return;
    };
    let desired = BevyCursorIcon::System(map_cursor_icon(input_state.cursor_icon));
    match existing {
        Some(mut current) => {
            if *current != desired {
                *current = desired;
            }
        }
        None => {
            commands.entity(entity).insert(desired);
        }
    }
}

fn shutdown_on_app_exit(
    mut exits: MessageReader<AppExit>,
    mut host: NonSendMut<PertUiHost>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
) {
    if exits.read().next().is_none() || host.is_shut_down() {
        return;
    }
    let errors = host.shutdown();
    for error in errors {
        bevy_log::error!("pert-ui-bevy shutdown error: {error}");
        diagnostics.shutdown_errors.push(error.to_string());
    }
}
