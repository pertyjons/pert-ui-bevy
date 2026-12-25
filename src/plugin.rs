//! Bevy 0.20 [`Plugin`] wiring [`crate::PertUiHost`] into Bevy schedules.

use crate::{
    PertUiConfig, PertUiHost, PertUiInputState, PertUiLatestFrame, PertUiTexture, map_cursor_icon,
};
#[cfg(feature = "winit")]
use bevy_app::Startup;
use bevy_app::{App, AppExit, Last, Plugin, PostUpdate, PreUpdate};
#[cfg(feature = "cpu")]
use bevy_asset::{AssetEventSystems, Assets};
use bevy_ecs::{
    entity::Entity,
    message::MessageReader,
    query::With,
    resource::Resource,
    schedule::{IntoScheduleConfigs, SystemSet},
    system::{Commands, NonSendMut, Query, Res, ResMut},
};
#[cfg(feature = "cpu")]
use bevy_image::Image;
use bevy_window::{CursorIcon as BevyCursorIcon, CursorSystems, PrimaryWindow, Window};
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
pub enum PertUiSystems {
    /// Drains raw window input and dispatches it into `pert-ui` (`PreUpdate`).
    Input,
    /// Synchronizes Bevy primary window dimensions and scale factor (`PreUpdate`).
    SyncViewport,
    /// Flushes `pert-ui`, paints damaged scenes, and updates [`PertUiLatestFrame`] (`PostUpdate`).
    Flush,
    /// Uploads damaged scenes to [`PertUiTexture`] (`PostUpdate`).
    Render,
    /// Synchronizes resolved cursor icon and IME state back to Bevy windows (`PostUpdate`).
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
        self.last_error = Some(message);
        self.error_count = self.error_count.saturating_add(1);
    }
}

#[derive(Clone, Copy, Debug, Resource)]
struct PluginRuntimeOptions {
    sync_cursor_icon: bool,
    #[cfg(feature = "cpu")]
    enable_cpu_texture: bool,
}

/// Bevy 0.20 plugin that hosts a [`PertUiHost`] on Bevy's main thread.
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
            enable_cpu_texture,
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

        #[cfg(not(feature = "cpu"))]
        let _ = enable_cpu_texture;

        app.insert_non_send(host)
            .init_resource::<PertUiInputState>()
            .init_resource::<PertUiLatestFrame>()
            .init_resource::<PertUiTexture>()
            .insert_resource(diagnostics)
            .insert_resource(PluginRuntimeOptions {
                sync_cursor_icon,
                #[cfg(feature = "cpu")]
                enable_cpu_texture,
            });

        #[cfg(feature = "cpu")]
        if enable_cpu_texture {
            app.insert_non_send(PertUiCpuPresenter::new());
        }

        #[cfg(feature = "winit")]
        {
            app.insert_non_send(RawInputState::default());
            app.add_systems(Startup, install_winit_wake_delivery);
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
        .configure_sets(
            PostUpdate,
            PertUiSystems::SyncWindowState.before(CursorSystems::Update),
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
        .add_systems(Last, shutdown_on_app_exit);

        #[cfg(feature = "cpu")]
        if enable_cpu_texture {
            // Write the image before Bevy publishes asset changes, or the new
            // texture reaches the renderer one update late.
            app.configure_sets(PostUpdate, PertUiSystems::Render.before(AssetEventSystems))
                .add_systems(PostUpdate, render_cpu_texture.in_set(PertUiSystems::Render));
        }
    }
}

#[cfg(feature = "winit")]
fn install_winit_wake_delivery(
    host: NonSendMut<PertUiHost>,
    proxy: Option<Res<bevy_winit::EventLoopProxyWrapper>>,
) {
    let Some(proxy) = proxy else {
        return;
    };
    let proxy = (*proxy).clone();
    host.runtime()
        .set_wake_delivery(move || proxy.send_event(bevy_winit::WinitUserEvent::WakeUp).is_ok());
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
    let primary_entity = primary.iter().next();
    let mut pointer_handled = false;
    let mut key_handled = false;

    for raw in events.read() {
        if let Some(expected) = primary_entity {
            let matches_primary = bevy_winit::WINIT_WINDOWS
                .with_borrow(|windows| windows.get_window_entity(raw.window_id) == Some(expected));
            if !matches_primary {
                continue;
            }
        }
        match raw_state.forward(host.runtime_mut(), &raw.event) {
            Ok(summary) => {
                pointer_handled |= summary.pointer_handled;
                key_handled |= summary.key_handled;
            }
            Err(err) => {
                diagnostics.record(err);
                if let Err(err) = host.runtime_mut().cancel_input() {
                    diagnostics.record(err);
                }
            }
        }
    }

    input_state.wants_pointer = pointer_handled;
    input_state.wants_keyboard = key_handled || host.runtime().focused().is_some();
    input_state.text_input_active = host.runtime().text_input_state().is_some();
}

fn sync_primary_viewport(
    mut host: NonSendMut<PertUiHost>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(window) = windows.iter().next() else {
        return;
    };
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
    input_state.wants_keyboard = host.runtime().focused().is_some();
    input_state.text_input_active = host.runtime().text_input_state().is_some();
    input_state.cursor_icon = host.runtime().cursor_icon();
}

#[cfg(feature = "cpu")]
fn render_cpu_texture(
    options: Res<PluginRuntimeOptions>,
    latest: Res<PertUiLatestFrame>,
    mut texture: ResMut<PertUiTexture>,
    mut presenter: NonSendMut<PertUiCpuPresenter>,
    mut diagnostics: ResMut<PertUiDiagnostics>,
    images: Option<ResMut<Assets<Image>>>,
) {
    if !options.enable_cpu_texture {
        return;
    }
    let (Some(frame), Some(mut images)) = (latest.frame.as_ref(), images) else {
        return;
    };
    if let Err(err) = presenter.sync_frame(frame, &mut texture, &mut images) {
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
