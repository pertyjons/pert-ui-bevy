//! The plugin and the order of its systems.

use crate::{
    SolidDiagnostics, SolidInputState, SolidLayout, SolidStats, SolidUi, input, keyboard, material,
    pointer, sync, touch,
};
use bevy_app::{App, AppExit, Last, OnAppExitSystems, Plugin, PostUpdate, PreUpdate};
use bevy_asset::{AssetEvent, AssetEventSystems};
use bevy_camera::visibility::VisibilitySystems;
use bevy_ecs::{
    message::MessageReader,
    schedule::{IntoScheduleConfigs, SystemSet},
    system::{NonSendMut, ResMut},
};
use bevy_image::Image;
use bevy_input::{
    InputSystems,
    gestures::PinchGesture,
    keyboard::KeyboardInput,
    mouse::{MouseButtonInput, MouseWheel},
    touch::TouchInput,
};
use bevy_transform::TransformSystems;
use bevy_window::{Ime, RequestRedraw, WindowFocused};
use pert_ui_bevy::{PertUiExternalTextures, PertUiSystems};
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
use {
    bevy_ecs::system::{Local, NonSend, Res},
    bevy_winit::EventLoopProxyWrapper,
    pert_ui_bevy::PertUiWaker,
    std::sync::Arc,
};

/// Ordered sets of [`PertUiSolidPlugin`], in `PostUpdate` unless they say
/// otherwise.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, SystemSet)]
#[non_exhaustive]
pub enum SolidSystems {
    /// Passes on the mouse, touches and the keyboard, in `PreUpdate`.
    Input,
    /// Updates the host and brings the entities in step with its scene.
    Sync,
    /// Moves buttons under the pointer, and tells the window about the cursor.
    Move,
}

/// Shows the [`crate::SolidUi`] of the world under its [`crate::SolidCanvas`].
///
/// It adds no other plugins, and needs those that `DefaultPlugins` has for
/// meshes, materials, images, transforms, visibility and input. The application has
/// its own camera and lights. Mark the camera with [`crate::SolidCamera`] to use the
/// interface through it.
#[derive(Clone, Copy, Debug, Default)]
pub struct PertUiSolidPlugin;

impl Plugin for PertUiSolidPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(material::plugin)
            .init_resource::<SolidLayout>()
            .init_resource::<SolidStats>()
            .init_resource::<SolidDiagnostics>()
            .init_resource::<SolidInputState>()
            .init_resource::<input::Hud>()
            .init_resource::<keyboard::HeldKeys>()
            .init_resource::<touch::Finger>()
            .init_resource::<PertUiExternalTextures>()
            .init_resource::<sync::Shown>()
            // Headless apps lack the plugins that register these.
            .add_message::<RequestRedraw>()
            .add_message::<AssetEvent<Image>>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseWheel>()
            .add_message::<PinchGesture>()
            .add_message::<TouchInput>()
            .add_message::<KeyboardInput>()
            .add_message::<Ime>()
            .add_message::<WindowFocused>()
            .configure_sets(
                PreUpdate,
                SolidSystems::Input
                    .after(InputSystems)
                    .after(PertUiSystems::Input),
            )
            .add_systems(
                PreUpdate,
                (
                    input::ask_hud,
                    keyboard::focus,
                    touch::touch,
                    input::point,
                    keyboard::type_keys,
                )
                    .chain()
                    .in_set(SolidSystems::Input),
            )
            .configure_sets(
                PostUpdate,
                (SolidSystems::Sync, SolidSystems::Move)
                    .chain()
                    .before(TransformSystems::Propagate)
                    .before(VisibilitySystems::CalculateBounds)
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(AssetEventSystems),
            )
            .add_systems(
                PostUpdate,
                (
                    (sync::follow_images, sync::sync)
                        .chain()
                        .in_set(SolidSystems::Sync),
                    (pointer::lift, input::sync_window).in_set(SolidSystems::Move),
                    sync::expect_images.after(AssetEventSystems),
                ),
            )
            // The ordinary interface also sets the cursor, and says what it is
            // beside this one.
            .configure_sets(
                PostUpdate,
                SolidSystems::Move.after(PertUiSystems::SyncWindowState),
            );
        // The app does not update again after an exit written in `Last`.
        app.add_message::<AppExit>()
            .add_systems(Last, shut_down.in_set(OnAppExitSystems));
        #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
        app.add_systems(PostUpdate, wake.after(SolidSystems::Sync));
    }
}

/// Lets components end while the world still exists.
fn shut_down(
    mut exits: MessageReader<AppExit>,
    ui: Option<NonSendMut<SolidUi>>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    let (Some(_), Some(mut ui)) = (exits.read().next(), ui) else {
        return;
    };
    if !ui.host().is_shut_down() {
        for error in ui.host_mut().shutdown() {
            diagnostics.record(error);
        }
    }
}

/// Wakes a reactive event loop when the interface has something to do.
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
fn wake(
    ui: Option<NonSend<SolidUi>>,
    proxy: Option<Res<EventLoopProxyWrapper>>,
    mut waker: Local<Option<(Arc<()>, PertUiWaker)>>,
    mut failed: Local<bool>,
    mut diagnostics: ResMut<SolidDiagnostics>,
) {
    let (Some(ui), Some(proxy), false) = (ui, proxy, *failed) else {
        // Stops its thread.
        *waker = None;
        return;
    };
    let same_ui = |identity: &Arc<()>| Arc::ptr_eq(identity, ui.identity());
    let (_, waker) = match &mut *waker {
        Some(waker) if same_ui(&waker.0) => waker,
        other => match PertUiWaker::new(ui.host(), &proxy) {
            Ok(waker) => other.insert((ui.identity().clone(), waker)),
            Err(error) => {
                *failed = true;
                return diagnostics.record(&error);
            }
        },
    };
    waker.schedule(ui.host());
}
