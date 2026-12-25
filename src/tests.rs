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

    // A second update with no changes must leave the image alone.
    let handle = handle.clone();
    let marker = vec![7; 160 * 100 * 4];
    app.world_mut()
        .resource_mut::<Assets<Image>>()
        .get_mut(&handle)
        .expect("Image asset exists")
        .data = Some(marker.clone());
    app.update();
    assert_eq!(
        app.world()
            .resource::<Assets<Image>>()
            .get(&handle)
            .and_then(|image| image.data.as_ref()),
        Some(&marker)
    );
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

    /// Limits work that stays overdue to a few hundred wakes per second.
    const MIN_DELAY: Duration = Duration::from_millis(4);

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
            assert!(wakes.recv_timeout(TIMEOUT).unwrap() >= now + MIN_DELAY);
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
mod input {
    use crate::{
        PertUiHost,
        input::winit_bridge::{RawInputState, unshifted_key},
    };
    use pert_ui::{
        CommandKey, Component, Element, EventContext, FontSource, InputOutcome, KeyCode, Point,
        PointerEvent, PointerKind, RuntimeError, UpdateContext, host::HostIntegration,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};
    use winit::{
        dpi::PhysicalPosition,
        event::{DeviceId, ElementState, MouseButton, WindowEvent},
        keyboard::ModifiersState,
    };

    #[test]
    fn a_shifted_key_is_unshifted_without_help_from_the_platform() {
        let unshifted = |physical, ch| unshifted_key(physical, CommandKey::Character(ch));
        assert_eq!(unshifted(KeyCode::KeyP, 'P'), CommandKey::Character('p'));
        // Swedish and US layouts type different characters with Shift+2.
        assert_eq!(unshifted(KeyCode::Digit2, '"'), CommandKey::Character('2'));
        assert_eq!(unshifted(KeyCode::Digit2, '@'), CommandKey::Character('2'));
        // On a French layout Shift types the digit itself.
        assert_eq!(unshifted(KeyCode::Digit2, '2'), CommandKey::Character('2'));
        let enter = CommandKey::Named(KeyCode::Enter);
        assert_eq!(unshifted_key(KeyCode::Enter, enter), enter);
    }

    fn press() -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        }
    }

    fn holding_control(host: &mut PertUiHost) -> RawInputState {
        let mut input = RawInputState::default();
        let event = WindowEvent::ModifiersChanged(ModifiersState::CONTROL.into());
        input.forward(host, &event).unwrap();
        assert!(host.runtime().keyboard().modifiers().control);
        input
    }

    /// Winit does not report a held key again, so the next event must.
    #[test]
    fn held_modifiers_survive_cancelled_input_and_a_hidden_window() {
        let mut host = PertUiHost::new(FontSource::none());
        let mut input = holding_control(&mut host);
        host.runtime_mut().cancel_input().unwrap();
        assert!(!host.runtime().keyboard().modifiers().control);
        let moved = WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(1.0, 1.0),
        };
        input.forward(&mut host, &moved).unwrap();
        assert!(host.runtime().keyboard().modifiers().control);

        host.set_occluded(true).unwrap();
        host.set_occluded(false).unwrap();
        assert!(!host.runtime().keyboard().modifiers().control);
        input.forward(&mut host, &press()).unwrap();
        assert!(host.runtime().keyboard().modifiers().control);
    }

    #[test]
    fn a_click_advances_the_clock_of_an_idle_runtime() {
        let mut host = PertUiHost::new(FontSource::none());
        host.tick_at(Duration::ZERO).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let mut input = RawInputState::default();
        input.forward(&mut host, &press()).unwrap();
        assert!(host.runtime().now() >= Duration::from_millis(5));
    }

    struct PressRecorder(Rc<RefCell<Vec<Point>>>);

    impl Component for PressRecorder {
        fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }

        fn pointer_input(
            &mut self,
            _: &mut EventContext,
            event: PointerEvent,
        ) -> Result<InputOutcome, RuntimeError> {
            if matches!(event.kind(), PointerKind::Press(_)) {
                self.0.borrow_mut().push(event.position());
            }
            Ok(InputOutcome::Ignored)
        }
    }

    #[test]
    fn a_resting_pointer_follows_a_scale_change() {
        let presses = Rc::new(RefCell::new(Vec::new()));
        let mut host = PertUiHost::new(FontSource::none());
        host.sync_viewport(400, 400, 1.0).unwrap();
        host.mount_tree(Element::new("panel", PressRecorder(presses.clone())))
            .unwrap();
        host.tick_at(Duration::ZERO).unwrap();
        let mut input = RawInputState::default();
        let moved = WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(200.0, 100.0),
        };
        input.forward(&mut host, &moved).unwrap();
        host.sync_viewport(400, 400, 2.0).unwrap();
        input.forward(&mut host, &press()).unwrap();
        assert_eq!(*presses.borrow(), [Point::new(100.0, 50.0).unwrap()]);
    }
}

struct Focusable;

impl Component for Focusable {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn focusable(&self) -> bool {
        true
    }
}

fn focused_host() -> (PertUiHost, pert_ui::WidgetId) {
    let mut host = PertUiHost::new(FontSource::none());
    let field = host.mount_tree(Element::new("field", Focusable)).unwrap();
    host.runtime_mut().focus(&field).unwrap();
    (host, field)
}

#[test]
fn visibility_reports_before_the_first_viewport_keep_focus() {
    let (mut host, field) = focused_host();
    host.set_occluded(false).unwrap();
    assert_eq!(host.runtime().focused(), Some(field));
}

#[test]
fn focus_returns_only_with_the_focus_of_a_visible_window() {
    let (mut host, field) = focused_host();
    host.sync_viewport(64, 64, 1.0).unwrap();
    host.set_occluded(true).unwrap();
    host.set_focused(false);
    host.set_occluded(false).unwrap();
    host.tick_at(Duration::from_millis(1)).unwrap();
    assert_eq!(host.runtime().focused(), None);

    host.set_focused(true);
    host.tick_at(Duration::from_millis(2)).unwrap();
    assert_eq!(host.runtime().focused(), Some(field));
}

#[cfg(feature = "cpu")]
#[test]
fn a_replaced_primary_window_does_not_inherit_occlusion() {
    use bevy_window::WindowOccluded;

    let mut app = App::new();
    app.init_resource::<Assets<Image>>();
    app.add_plugins(PertUiPlugin::with_config(
        PertUiConfig::new().with_font_source(FontSource::none()),
    ));
    let first = app
        .world_mut()
        .spawn((Window::default(), PrimaryWindow))
        .id();
    app.world_mut().write_message(WindowOccluded {
        window: first,
        occluded: true,
    });
    app.update();
    assert!(!app.world().non_send::<PertUiHost>().is_visible());

    app.world_mut().despawn(first);
    app.update();
    assert!(!app.world().non_send::<PertUiHost>().is_visible());

    app.world_mut().spawn((Window::default(), PrimaryWindow));
    app.update();
    assert!(app.world().non_send::<PertUiHost>().is_visible());
}

#[cfg(feature = "cpu")]
#[test]
fn an_exit_written_when_the_window_closes_shuts_the_runtime_down() {
    use bevy_app::{Last, OnAppExitSystems};
    use bevy_ecs::message::MessageWriter;

    let mut app = App::new();
    app.add_plugins(PertUiPlugin::with_config(
        PertUiConfig::new().with_font_source(FontSource::none()),
    ));
    // Bevy's `WindowPlugin` writes the exit in `Last`, before this set.
    app.add_systems(
        Last,
        (|mut exit: MessageWriter<AppExit>| {
            exit.write(AppExit::Success);
        })
        .before(OnAppExitSystems),
    );
    app.update();
    assert!(app.world().non_send::<PertUiHost>().is_shut_down());
}

#[cfg(feature = "present")]
#[test]
fn a_renderer_without_the_blit_plugin_is_reported() {
    use bevy_app::{Plugin, SubApp};

    let mut app = App::new();
    app.insert_sub_app(bevy_render::RenderApp, SubApp::new());
    let plugin =
        PertUiPlugin::with_config(PertUiConfig::new().with_font_source(FontSource::none()));
    plugin.build(&mut app);
    plugin.finish(&mut app);
    assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 1);
}

#[cfg(feature = "cpu")]
#[test]
fn an_older_frame_does_not_replace_a_newer_one() {
    use crate::PertUiCpuPresenter;

    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(8, 8, 1.0).unwrap();
    let old = host.tick_at(Duration::ZERO).unwrap().unwrap();
    host.sync_viewport(16, 16, 1.0).unwrap();
    let new = host.tick_at(Duration::from_millis(1)).unwrap().unwrap();

    let mut presenter = PertUiCpuPresenter::new();
    let mut texture = PertUiTexture::default();
    let mut images = Assets::<Image>::default();
    assert!(
        presenter
            .sync_frame(&new, &mut texture, &mut images)
            .unwrap()
    );
    assert!(
        !presenter
            .sync_frame(&old, &mut texture, &mut images)
            .unwrap()
    );
    assert_eq!(texture.uploaded_revision(), new.revision());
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
