use crate::{BackgroundPolicy, PertUiHost, map_cursor_icon};
#[cfg(feature = "cpu")]
use crate::{
    PertUiConfig, PertUiDiagnostics, PertUiLatestFrame, PertUiPlugin, PertUiSystems, PertUiTexture,
};
#[cfg(feature = "cpu")]
use bevy_app::{App, AppExit, PostUpdate};
#[cfg(feature = "cpu")]
use bevy_asset::{AssetEventSystems, Assets};
#[cfg(feature = "cpu")]
use bevy_ecs::schedule::{IntoScheduleConfigs, Schedules};
#[cfg(feature = "cpu")]
use bevy_image::Image;
#[cfg(feature = "cpu")]
use bevy_render::render_resource::TextureFormat;
use bevy_window::SystemCursorIcon;
#[cfg(feature = "cpu")]
use bevy_window::{PrimaryWindow, Window, WindowResolution};
#[cfg(feature = "cpu")]
use pert_ui::FontData;
use pert_ui::{
    Color, Component, DrawError, Element, FontSource, Painter, Rect, RuntimeError, UpdateContext,
};
use std::time::Duration;

struct SolidPanel(Color);

impl Component for SolidPanel {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::from_size(painter.size()), self.0);
        Ok(())
    }
}

#[cfg(feature = "cpu")]
fn noto_fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

#[test]
fn host_paints_only_when_damaged_and_tracks_revision() {
    let mut host = PertUiHost::new(FontSource::none());
    assert!(host.sync_viewport(320, 200, 2.0).unwrap());
    assert!(!host.sync_viewport(320, 200, 2.0).unwrap());

    host.mount_tree(Element::new("panel", SolidPanel(Color::ACCENT)))
        .unwrap();

    let first = host
        .tick_at(Duration::from_millis(16))
        .unwrap()
        .expect("initial tick paints a frame");
    assert_eq!(first.revision().get(), 1);
    assert_eq!(
        (first.extent().width(), first.extent().height()),
        (320, 200)
    );

    // A settled scene must not re-paint or bump revision.
    let second = host.tick_at(Duration::from_millis(32)).unwrap();
    assert!(second.is_none());
    assert_eq!(host.revision().get(), 1);

    // Resizing the viewport invalidates presentation and bumps revision.
    assert!(host.sync_viewport(640, 400, 2.0).unwrap());
    let third = host
        .tick_at(Duration::from_millis(48))
        .unwrap()
        .expect("resize triggers a fresh paint");
    assert_eq!(third.revision().get(), 2);
    assert_eq!(
        (third.extent().width(), third.extent().height()),
        (640, 400)
    );

    assert!(host.shutdown().is_empty());
    assert!(host.is_shut_down());
}

#[test]
fn transparent_background_policy_clears_root_alpha_to_zero() {
    let mut host = PertUiHost::new(FontSource::none());
    host.apply_background(BackgroundPolicy::Transparent)
        .unwrap();
    host.sync_viewport(64, 64, 1.0).unwrap();
    let frame = host
        .tick_at(Duration::ZERO)
        .unwrap()
        .expect("empty transparent scene still produces a frame");
    assert_eq!(frame.scene().background().alpha(), 0.0);
    assert!(host.shutdown().is_empty());
}

#[test]
fn cursor_mapping_covers_all_standard_icons() {
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Default),
        SystemCursorIcon::Default
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Text),
        SystemCursorIcon::Text
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Pointer),
        SystemCursorIcon::Pointer
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::ResizeHorizontal),
        SystemCursorIcon::EwResize
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::ResizeVertical),
        SystemCursorIcon::NsResize
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::NoDrop),
        SystemCursorIcon::NoDrop
    );
}

#[cfg(feature = "cpu")]
#[test]
fn plugin_runs_headless_bevy_app_and_uploads_srgb_texture() {
    let mut app = App::new();
    app.add_message::<AppExit>();
    #[cfg(feature = "winit")]
    app.add_message::<bevy_winit::RawWinitWindowEvent>();
    app.init_resource::<Assets<Image>>();
    app.add_plugins(PertUiPlugin::with_config(
        PertUiConfig::new()
            .with_font_source(noto_fonts())
            .with_background(BackgroundPolicy::Theme),
    ));

    // Spawn a synthetic primary window with physical size 160x100 at scale 2.0.
    app.world_mut().spawn((
        Window {
            resolution: WindowResolution::new(160, 100).with_scale_factor_override(2.0),
            ..Default::default()
        },
        PrimaryWindow,
    ));

    // Mount a pert-ui tree onto the NonSend host.
    {
        let mut host = app.world_mut().non_send_mut::<PertUiHost>();
        host.mount_tree(Element::new("root", SolidPanel(Color::ACCENT)))
            .unwrap();
    }

    app.update();

    let diagnostics = app.world().resource::<PertUiDiagnostics>();
    assert_eq!(
        diagnostics.error_count(),
        0,
        "{:?}",
        diagnostics.last_error()
    );

    let latest = app.world().resource::<PertUiLatestFrame>();
    let frame = latest.frame().expect("first update painted a frame");
    assert_eq!(frame.revision().get(), 1);

    let texture = app.world().resource::<PertUiTexture>();
    assert_eq!(texture.uploaded_revision().get(), 1);
    let handle = texture.image().expect("CPU texture was created");
    let images = app.world().resource::<Assets<Image>>();
    let image = images.get(handle).expect("Image asset exists");
    assert_eq!(image.texture_descriptor.size.width, 160);
    assert_eq!(image.texture_descriptor.size.height, 100);
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(image.data.as_ref().map(Vec::len), Some(160 * 100 * 4));

    // A second update with no changes keeps revision and avoids re-uploading.
    app.update();
    assert_eq!(
        app.world()
            .resource::<PertUiTexture>()
            .uploaded_revision()
            .get(),
        1
    );

    // Sending AppExit cleanly shuts down the pert-ui runtime.
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert!(app.world().non_send::<PertUiHost>().is_shut_down());
}

#[test]
fn background_change_after_shutdown_is_reported() {
    let mut host = PertUiHost::new(FontSource::none());
    assert!(host.shutdown().is_empty());
    assert!(
        host.apply_background(BackgroundPolicy::Transparent)
            .is_err()
    );
}

#[cfg(feature = "cpu")]
#[test]
fn render_set_is_ordered_before_asset_events() {
    let mut app = App::new();
    app.add_plugins(PertUiPlugin::with_config(
        PertUiConfig::new().with_font_source(FontSource::none()),
    ));
    // Demanding the opposite order must produce a cycle. This checks the
    // constraint itself; without it, systems can still happen to run in the
    // right order.
    app.configure_sets(PostUpdate, AssetEventSystems.before(PertUiSystems::Render));

    let mut schedule = app
        .world_mut()
        .resource_mut::<Schedules>()
        .remove(PostUpdate)
        .expect("the plugin adds PostUpdate systems");
    assert!(schedule.initialize(app.world_mut()).is_err());
}

#[test]
fn occluded_window_paints_again_once_visible() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(64, 64, 1.0).unwrap();
    host.mount_tree(Element::new("panel", SolidPanel(Color::ACCENT)))
        .unwrap();
    host.set_occluded(true).unwrap();
    // A resize while hidden must neither reveal the window nor paint.
    host.sync_viewport(32, 32, 1.0).unwrap();
    assert!(host.tick_at(Duration::from_millis(16)).unwrap().is_none());

    host.set_occluded(false).unwrap();
    let frame = host
        .tick_at(Duration::from_millis(32))
        .unwrap()
        .expect("revealing the window paints it");
    assert_eq!((frame.extent().width(), frame.extent().height()), (32, 32));
}

#[cfg(feature = "winit")]
mod wake {
    use crate::wake::DeadlineWaker;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    /// Far longer than any wake below should take, even on a loaded machine.
    const TIMEOUT: Duration = Duration::from_secs(10);

    fn waker() -> (DeadlineWaker, mpsc::Receiver<Instant>) {
        let (sender, wakes) = mpsc::channel();
        let waker = DeadlineWaker::new(move || sender.send(Instant::now()).is_ok()).unwrap();
        (waker, wakes)
    }

    #[test]
    fn a_deadline_wakes_once_and_never_early() {
        let (mut waker, wakes) = waker();
        let now = Instant::now();
        let deadline = now + Duration::from_millis(30);
        waker.schedule(Some(deadline), now);
        waker.schedule(Some(deadline), now);
        assert!(wakes.recv_timeout(TIMEOUT).unwrap() >= deadline);
        drop(waker);
        assert!(wakes.try_recv().is_err());
    }

    #[test]
    fn a_new_deadline_replaces_the_pending_one() {
        let (mut waker, wakes) = waker();
        let now = Instant::now();
        waker.schedule(Some(now + TIMEOUT * 100), now);
        waker.schedule(Some(now + Duration::from_millis(5)), now);
        assert!(wakes.recv_timeout(TIMEOUT).is_ok());
    }

    #[test]
    fn overdue_work_wakes_every_time_but_with_a_delay() {
        let (mut waker, wakes) = waker();
        let overdue = Instant::now();
        for _ in 0..2 {
            let now = Instant::now();
            waker.schedule(Some(overdue), now);
            assert!(wakes.recv_timeout(TIMEOUT).unwrap() > now);
        }
    }

    #[test]
    fn dropping_the_waker_cancels_a_pending_deadline() {
        let (mut waker, wakes) = waker();
        let now = Instant::now();
        waker.schedule(Some(now + TIMEOUT * 100), now);
        drop(waker);
        assert!(wakes.try_recv().is_err());
    }
}

#[cfg(feature = "winit")]
#[test]
fn held_modifiers_survive_a_cancelled_event() {
    use crate::input::winit_bridge::RawInputState;
    use winit::{
        event::{DeviceId, ElementState, MouseButton, WindowEvent},
        keyboard::ModifiersState,
    };

    let mut host = PertUiHost::new(FontSource::none());
    let runtime = host.runtime_mut();
    let mut input = RawInputState::default();
    input
        .forward(
            runtime,
            &WindowEvent::ModifiersChanged(ModifiersState::CONTROL.into()),
        )
        .unwrap();
    assert!(runtime.keyboard().modifiers().control);

    input.cancel(runtime).unwrap();
    assert!(!runtime.keyboard().modifiers().control);

    // Winit does not report the held key again, so the next input must.
    input
        .forward(
            runtime,
            &WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state: ElementState::Pressed,
                button: MouseButton::Left,
            },
        )
        .unwrap();
    assert!(runtime.keyboard().modifiers().control);
}

#[cfg(feature = "clipboard")]
mod clipboard {
    use crate::clipboard::{DesktopClipboard, classify};
    use pert_ui::{Clipboard, ClipboardError};

    #[test]
    fn failures_keep_their_class_and_description() {
        assert_eq!(
            classify(&arboard::Error::ContentNotAvailable),
            ClipboardError::NoText
        );
        assert_eq!(
            classify(&arboard::Error::ClipboardOccupied),
            ClipboardError::Busy
        );
        assert_eq!(
            classify(&arboard::Error::Unknown {
                description: "display server timeout".into()
            }),
            ClipboardError::Failed("display server timeout".into())
        );
    }

    /// Only reads, so that it leaves the user's clipboard alone, and never
    /// prints what it finds.
    #[test]
    #[ignore = "requires a desktop session"]
    fn the_desktop_clipboard_is_reachable() {
        let result = DesktopClipboard::default().read_text().map(drop);
        assert!(
            matches!(result, Ok(()) | Err(ClipboardError::NoText)),
            "{result:?}"
        );
    }
}
