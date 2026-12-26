use crate::{BackgroundPolicy, PertUiHost, map_cursor_icon};
#[cfg(any(feature = "cpu", feature = "present"))]
use crate::{PertUiConfig, PertUiDiagnostics, PertUiPlugin};
#[cfg(feature = "cpu")]
use crate::{PertUiLatestFrame, PertUiSystems, PertUiTexture};
#[cfg(any(feature = "cpu", feature = "present"))]
use bevy_app::App;
#[cfg(feature = "cpu")]
use bevy_app::{AppExit, PostUpdate};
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
fn example_fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(include_bytes!(
            "../examples/assets/fonts/ChakraPetch-Medium.ttf"
        )),
        FontData::from_static(include_bytes!(
            "../examples/assets/fonts/ShareTechMono-Regular.ttf"
        )),
    )
    .expect("the fonts of the examples are valid")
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
            .with_font_source(example_fonts())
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
        input::winit_bridge::{DispatchSummary, RawInputState, unshifted_key},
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

    use pert_ui::{
        Constraints, MeasureContext, ReadSignal, Signal, Size,
        prelude::{Column, Container, IntoElement},
    };

    fn button(state: ElementState, button: MouseButton) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button,
        }
    }

    fn moved(x: f64, y: f64) -> WindowEvent {
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(x, y),
        }
    }

    /// A square without controls.
    struct Panel {
        side: ReadSignal<f32>,
        shown: f32,
    }

    impl Component for Panel {
        fn update(&mut self, cx: &mut UpdateContext) -> Result<(), RuntimeError> {
            self.shown = cx.read(&self.side)?;
            Ok(())
        }

        fn measure(&self, _: &MeasureContext<'_>, _: Constraints) -> Result<Size, RuntimeError> {
            Ok(Size::new(self.shown, self.shown)?)
        }
    }

    /// A HUD with a panel in the upper left 100 x 100 pixels, and its side.
    fn hud() -> (PertUiHost, RawInputState, Signal<f32>) {
        let mut host = PertUiHost::new(FontSource::none());
        host.sync_viewport(400, 400, 1.0).unwrap();
        let side = host.runtime_mut().signal(100.0);
        let panel = Panel {
            side: side.read_only(),
            shown: 0.0,
        };
        let column = Column::new([Element::new("panel", panel)]).key("hud");
        let page = Container::page(column.with_pass_through(true)).key("root");
        host.mount_tree(page.with_pass_through(true)).unwrap();
        host.tick_at(Duration::ZERO).unwrap();
        (host, RawInputState::default(), side)
    }

    /// Whether the UI wants the pointer in an update with `events`.
    fn update(host: &mut PertUiHost, input: &mut RawInputState, events: &[WindowEvent]) -> bool {
        let mut summary = DispatchSummary::default();
        for event in events {
            summary.add(input.forward(host, event).unwrap());
        }
        input.wants_pointer(host, summary)
    }

    const PRESSED: ElementState = ElementState::Pressed;
    const RELEASED: ElementState = ElementState::Released;
    const LEFT: MouseButton = MouseButton::Left;

    #[test]
    fn a_panel_without_controls_wants_the_pointer() {
        let (mut host, mut input, _) = hud();
        assert!(!update(&mut host, &mut input, &[]), "not in the window yet");
        assert!(update(&mut host, &mut input, &[moved(50.0, 50.0)]));
        assert!(update(&mut host, &mut input, &[]), "at rest");
        assert!(update(&mut host, &mut input, &[button(PRESSED, LEFT)]));
        // The UI keeps the button outside the panel until it is released.
        assert!(update(&mut host, &mut input, &[moved(300.0, 300.0)]));
        assert!(update(&mut host, &mut input, &[button(RELEASED, LEFT)]));
        assert!(!update(&mut host, &mut input, &[]));
        assert!(!update(&mut host, &mut input, &[button(PRESSED, LEFT)]));
        let left = WindowEvent::CursorLeft {
            device_id: DeviceId::dummy(),
        };
        update(
            &mut host,
            &mut input,
            &[button(RELEASED, LEFT), moved(50.0, 50.0)],
        );
        assert!(!update(&mut host, &mut input, &[left]));
    }

    #[test]
    fn a_drag_in_the_game_stays_there_over_a_panel() {
        let (mut host, mut input, _) = hud();
        let start = [moved(300.0, 300.0), button(PRESSED, LEFT)];
        assert!(!update(&mut host, &mut input, &start));
        assert!(!update(&mut host, &mut input, &[moved(50.0, 50.0)]));
        // The game sees the end of its drag, also with motion after it.
        let end = [button(RELEASED, LEFT), moved(51.0, 50.0)];
        assert!(!update(&mut host, &mut input, &end));
        assert!(update(&mut host, &mut input, &[]));
    }

    #[test]
    fn a_whole_click_in_one_update_has_the_right_owner() {
        let click = |x| {
            [
                moved(x, 50.0),
                button(PRESSED, LEFT),
                button(RELEASED, LEFT),
            ]
        };
        let (mut host, mut input, _) = hud();
        assert!(update(&mut host, &mut input, &click(50.0)));
        assert!(!update(&mut host, &mut input, &click(300.0)));
    }

    #[test]
    fn a_panel_that_opens_under_a_resting_pointer_wants_it() {
        let (mut host, mut input, side) = hud();
        assert!(!update(&mut host, &mut input, &[moved(300.0, 300.0)]));
        side.set(400.0).unwrap();
        host.flush_now().unwrap();
        assert!(update(&mut host, &mut input, &[]));
    }

    #[test]
    fn a_press_in_the_game_releases_the_focus_of_the_ui() {
        let (mut host, mut input, _) = hud();
        let field = Element::new("field", super::Focusable).with_pass_through(true);
        let field = host.mount_tree(field).unwrap();
        host.flush_now().unwrap();
        host.runtime_mut().focus(&field).unwrap();

        let on_panel = [moved(50.0, 50.0), button(PRESSED, LEFT)];
        update(&mut host, &mut input, &on_panel);
        assert_eq!(host.runtime().focused(), Some(field.clone()));
        // The panel still holds the left button.
        let right = button(PRESSED, MouseButton::Right);
        update(&mut host, &mut input, &[moved(300.0, 300.0), right]);
        assert_eq!(host.runtime().focused(), Some(field));
        update(&mut host, &mut input, &[button(RELEASED, LEFT)]);
        update(&mut host, &mut input, &[button(PRESSED, LEFT)]);
        assert_eq!(host.runtime().focused(), None);
    }

    #[test]
    fn a_lost_focus_ends_a_drag_in_the_game() {
        let (mut host, mut input, _) = hud();
        let start = [
            moved(300.0, 300.0),
            button(PRESSED, LEFT),
            moved(50.0, 50.0),
        ];
        assert!(!update(&mut host, &mut input, &start));
        assert!(update(
            &mut host,
            &mut input,
            &[WindowEvent::Focused(false)]
        ));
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

#[test]
fn replacing_and_removing_an_external_image_preserves_other_identities() {
    use crate::{PertUiExternalTextures, TextureUpdate};
    let mut registry = PertUiExternalTextures::default();
    let mut images = bevy_asset::Assets::<bevy_image::Image>::default();
    let first = images.add(bevy_image::Image::default());
    let second = images.add(bevy_image::Image::default());
    let id = registry
        .register(first.clone(), TextureUpdate::OnRequest)
        .unwrap();
    registry.replace(id, second.clone()).unwrap();
    assert_eq!(
        registry.get(id),
        Some((second.id(), TextureUpdate::OnRequest))
    );
    registry.unregister(id).unwrap();
    let next = registry.register(first, TextureUpdate::EveryFrame).unwrap();
    assert_ne!(id, next);
    assert!(registry.get(id).is_none());
    assert!(registry.mark_dirty(id).is_err());
    assert!(registry.replace(id, second).is_err());
    assert!(registry.unregister(id).is_err());
}

#[cfg(any(feature = "cpu", feature = "gpu"))]
struct Preview(pert_ui::ExternalTextureId);

#[cfg(any(feature = "cpu", feature = "gpu"))]
impl Component for Preview {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }
    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        p.draw_external_texture(
            self.0,
            Rect::from_size(p.size()),
            pert_ui::ExternalTextureOptions::new()
                .with_alpha(pert_ui::ExternalTextureAlpha::Opaque),
        );
        p.fill_rect(Rect::new(4.0, 0.0, 4.0, 8.0)?, Color::WHITE);
        Ok(())
    }
}

#[cfg(feature = "cpu")]
#[test]
fn cpu_keeps_the_ui_over_a_missing_camera_image() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(8, 8, 1.0).unwrap();
    host.mount_tree(Element::new(
        "camera",
        Preview(pert_ui::ExternalTextureId::from_raw(1).unwrap()),
    ))
    .unwrap();
    let frame = host.tick_at(Duration::ZERO).unwrap().unwrap();
    let mut texture = PertUiTexture::default();
    let mut images = Assets::default();
    crate::PertUiCpuPresenter::default()
        .sync_frame(&frame, &mut texture, &mut images)
        .unwrap();
    let bytes = images
        .get(texture.image().unwrap())
        .unwrap()
        .data
        .as_ref()
        .unwrap();
    assert_eq!(&bytes[..4], &[0, 0, 0, 255]);
    assert_eq!(&bytes[24..28], &[255; 4]);

    // WebGPU startup may finish after the CPU presented this exact frame.
    #[cfg(feature = "gpu")]
    {
        let mut gpu = crate::PertUiGpuPresenter::default();
        assert!(gpu.sync_frame(&frame, &mut texture, &mut images));
        assert!(!gpu.sync_frame(&frame, &mut texture, &mut images));
    }
}

/// Drawing with a real render device, but without a window.
#[cfg(all(
    feature = "gpu",
    any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_arch = "wasm32"
    )
))]
mod gpu {
    use super::SolidPanel;
    use crate::{
        PertUiConfig, PertUiDiagnostics, PertUiGpuPresenter, PertUiHost, PertUiPlugin,
        PertUiTexture, UiRenderer,
    };
    use bevy::{
        prelude::*,
        render::{
            error_handler::{RenderErrorHandler, RenderErrorPolicy},
            gpu_readback::{Readback, ReadbackComplete},
            pipelined_rendering::PipelinedRenderingPlugin,
            render_resource::PollType,
            renderer::RenderDevice,
            settings::RenderCreation,
        },
        window::{ExitCondition, PrimaryWindow, WindowPlugin, WindowResolution},
    };
    use pert_ui::{Element, FontSource};
    use std::time::Duration;

    #[derive(Default, Resource)]
    struct Pixels(Vec<u8>);

    fn app(renderer: UiRenderer) -> App {
        let mut app = App::new();
        app.add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<PipelinedRenderingPlugin>(),
            PertUiPlugin::with_config(
                PertUiConfig::new()
                    .with_font_source(FontSource::none())
                    .with_renderer(renderer),
            ),
        ));
        app.finish();
        app.cleanup();
        app.world_mut().spawn((
            Window {
                resolution: WindowResolution::new(64, 16),
                ..default()
            },
            PrimaryWindow,
        ));
        app
    }

    fn mount(app: &mut App, color: pert_ui::Color) {
        let mut host = app.world_mut().non_send_mut::<PertUiHost>();
        host.mount_tree(Element::new("root", SolidPanel(color)))
            .unwrap();
    }

    fn image(app: &App) -> Handle<Image> {
        let texture = app.world().resource::<PertUiTexture>();
        texture.image().unwrap().clone()
    }

    /// The first pixel and the number of bytes of the UI on the GPU.
    fn drawn(app: &mut App) -> ([u8; 4], usize) {
        read_image(app, image(app))
    }

    fn read_image(app: &mut App, image: Handle<Image>) -> ([u8; 4], usize) {
        app.insert_resource(Pixels::default());
        let reader = app
            .world_mut()
            .spawn(Readback::texture(image))
            .observe(|done: On<ReadbackComplete>, mut pixels: ResMut<Pixels>| {
                pixels.0.clone_from(&done.data);
            })
            .id();
        for _ in 0..500 {
            app.update();
            if !app.world().resource::<Pixels>().0.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        app.world_mut().despawn(reader);
        let pixels = &app.world().resource::<Pixels>().0;
        (pixels[..4].try_into().unwrap(), pixels.len())
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn the_gpu_follows_the_ui_and_its_size() {
        let red = pert_ui::Color::from_srgb8(255, 0, 0, 255);
        let mut app = app(UiRenderer::Automatic);
        mount(&mut app, red);
        app.update();
        assert!(app.world().contains_resource::<PertUiGpuPresenter>());
        let first = image(&app);
        let images = app.world().resource::<Assets<Image>>();
        assert!(images.get(&first).unwrap().data.is_none());
        assert_eq!(drawn(&mut app), ([255, 0, 0, 255], 64 * 16 * 4));

        let mut windows = app.world_mut().query::<&mut Window>();
        let mut window = windows.single_mut(app.world_mut()).unwrap();
        window.resolution.set_physical_resolution(128, 32);
        assert_eq!(drawn(&mut app).1, 128 * 32 * 4);
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        assert_eq!(image(&app), first);

        let diagnostics = app.world().resource::<PertUiDiagnostics>();
        assert_eq!(diagnostics.last_error(), None);
    }

    fn source(app: &mut App, rgba: [u8; 4]) -> Handle<Image> {
        let mut image = Image::new_target_texture(
            64,
            16,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        );
        image.data = Some(rgba.repeat(64 * 16));
        app.world_mut().resource_mut::<Assets<Image>>().add(image)
    }

    fn preview(app: &mut App, source: Handle<Image>) -> pert_ui::ExternalTextureId {
        let id = app
            .world_mut()
            .resource_mut::<crate::PertUiExternalTextures>()
            .register(source, crate::TextureUpdate::OnRequest)
            .unwrap();
        app.world_mut()
            .non_send_mut::<PertUiHost>()
            .mount_tree(Element::new("camera", super::Preview(id)))
            .unwrap();
        id
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn external_images_rebind_without_a_ui_paint() {
        use crate::PertUiExternalTextures;
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        let id = preview(&mut app, red);
        app.update();
        let revision = app.world().resource::<PertUiTexture>().uploaded_revision();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        let green = source(&mut app, [0, 255, 0, 255]);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .replace(id, green.clone())
            .unwrap();
        assert_eq!(drawn(&mut app).0, [0, 255, 0, 255]);
        let mut replacement = Image::new_target_texture(
            16,
            16,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        );
        replacement.data = Some([0, 0, 255, 255].repeat(16 * 16));
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(green.id(), replacement)
            .unwrap();
        assert_eq!(drawn(&mut app).0, [0, 0, 255, 255]);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .unregister(id)
            .unwrap();
        assert_eq!(drawn(&mut app).0, [0, 0, 0, 255]);
        assert_eq!(
            app.world().resource::<PertUiTexture>().uploaded_revision(),
            revision
        );
        assert_eq!(
            app.world().resource::<PertUiDiagnostics>().last_error(),
            None
        );
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn hiding_the_primary_window_only_pauses_its_own_texture() {
        use crate::{PertUiExternalTextures, TextureUpdate};
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        let id = preview(&mut app, red);
        app.update();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);

        let mut windows = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>();
        windows.single_mut(app.world_mut()).unwrap().visible = false;
        let green = source(&mut app, [0, 255, 0, 255]);
        {
            let mut registry = app.world_mut().resource_mut::<PertUiExternalTextures>();
            registry.replace(id, green).unwrap();
            registry.set_update(id, TextureUpdate::EveryFrame).unwrap();
        }

        // A second host samples the same source while the window is hidden.
        let mut other = PertUiHost::new(FontSource::none());
        other.sync_viewport(64, 16, 1.0).unwrap();
        other
            .mount_tree(Element::new("other", super::Preview(id)))
            .unwrap();
        let frame = other.tick_at(Duration::ZERO).unwrap().unwrap();
        let mut texture = PertUiTexture::default();
        app.world_mut()
            .resource_scope(|world, mut gpu: Mut<PertUiGpuPresenter>| {
                assert!(gpu.sync_frame(
                    &frame,
                    &mut texture,
                    &mut world.resource_mut::<Assets<Image>>()
                ));
            });
        app.update();
        assert_eq!(
            read_image(&mut app, texture.image().unwrap().clone()).0,
            [0, 255, 0, 255]
        );
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        windows.single_mut(app.world_mut()).unwrap().visible = true;
        app.update();
        assert_eq!(drawn(&mut app).0, [0, 255, 0, 255]);
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn removing_the_registry_unbinds_sources_until_restored() {
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        preview(&mut app, red);
        app.update();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        let registry = app
            .world_mut()
            .remove_resource::<crate::PertUiExternalTextures>()
            .unwrap();
        assert_eq!(drawn(&mut app).0, [0, 0, 0, 255]);
        app.insert_resource(registry);
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        assert_eq!(
            app.world().resource::<PertUiDiagnostics>().last_error(),
            None
        );
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn a_failed_live_encode_waits_for_invalidation_and_recovers() {
        use crate::{PertUiExternalTextures, TextureUpdate};
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        let id = preview(&mut app, red);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .set_update(id, TextureUpdate::EveryFrame)
            .unwrap();
        app.update();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        let output = image(&app);
        let resize = |app: &mut App, width| {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            images
                .get_mut(&output)
                .unwrap()
                .texture_descriptor
                .size
                .width = width;
        };
        // Mismatched output dimensions fail the renderer's encode preflight.
        resize(&mut app, 128);
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 1);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .mark_dirty(id)
            .unwrap();
        for _ in 0..6 {
            app.update();
        }
        assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 2);
        resize(&mut app, 64);
        app.update();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 2);
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn a_feedback_loop_falls_back_once_and_recovers() {
        use crate::PertUiExternalTextures;
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        let id = preview(&mut app, red.clone());
        app.update();
        let own = image(&app);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .replace(id, own)
            .unwrap();
        assert_eq!(drawn(&mut app).0, [0, 0, 0, 255]);
        assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 1);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .replace(id, red)
            .unwrap();
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        assert_eq!(app.world().resource::<PertUiDiagnostics>().error_count(), 1);
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn a_single_refresh_samples_the_current_camera_frame() {
        use crate::{PertUiExternalTextures, TextureUpdate};
        let mut app = app(UiRenderer::Automatic);
        let target = source(&mut app, [0, 0, 0, 255]);
        let id = preview(&mut app, target.clone());
        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                Camera {
                    clear_color: Color::srgb(1., 0., 0.).into(),
                    ..default()
                },
                bevy::camera::RenderTarget::Image(target.into()),
            ))
            .id();
        app.update();
        let revision = app.world().resource::<PertUiTexture>().uploaded_revision();
        // Warm up Bevy's camera pipeline before testing one-shot updates.
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .set_update(id, TextureUpdate::EveryFrame)
            .unwrap();
        for _ in 0..100 {
            if drawn(&mut app).0 == [255, 0, 0, 255] {
                break;
            }
        }
        assert_eq!(drawn(&mut app).0, [255, 0, 0, 255]);
        app.world_mut()
            .get_mut::<Camera>(camera)
            .unwrap()
            .clear_color = Color::srgb(1., 1., 0.).into();
        app.update();
        assert_eq!(drawn(&mut app).0, [255, 255, 0, 255]);
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .set_update(id, TextureUpdate::OnRequest)
            .unwrap();
        app.world_mut()
            .get_mut::<Camera>(camera)
            .unwrap()
            .clear_color = Color::srgb(0., 1., 0.).into();
        assert_eq!(drawn(&mut app).0, [255, 255, 0, 255]);
        // Blue is only submitted in the same frame as the one-shot UI draw.
        // An early queue.submit would sample the preceding green frame.
        app.world_mut()
            .get_mut::<Camera>(camera)
            .unwrap()
            .clear_color = Color::srgb(0., 0., 1.).into();
        app.world_mut()
            .resource_mut::<PertUiExternalTextures>()
            .mark_dirty(id)
            .unwrap();
        app.update();
        assert_eq!(drawn(&mut app).0, [0, 0, 255, 255]);
        assert_eq!(
            app.world().resource::<PertUiTexture>().uploaded_revision(),
            revision
        );
    }

    /// Nothing is read before the loss: Bevy's readback keeps buffers of the old
    /// device, and panics.
    #[test]
    #[ignore = "requires a GPU"]
    fn a_new_device_draws_the_scene_again_without_a_repaint() {
        let mut app = app(UiRenderer::Automatic);
        let red = source(&mut app, [255, 0, 0, 255]);
        preview(&mut app, red);
        app.update();
        app.insert_resource(RenderErrorHandler(|_, _, _| {
            RenderErrorPolicy::Recover(RenderCreation::default())
        }));
        let revision = app.world().resource::<PertUiTexture>().uploaded_revision();
        let device = app.world().resource::<RenderDevice>().clone();
        // Devices of different `wgpu` instances can have equal identities.
        let replaced = |app: &App| app.world().resource_ref::<RenderDevice>().last_changed();
        let before = replaced(&app);
        device.wgpu_device().destroy();
        for _ in 0..200 {
            // Bevy learns of the loss while the old device is polled.
            device.poll(PollType::Poll).ok();
            app.update();
            if replaced(&app) != before {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_ne!(replaced(&app), before);
        assert_eq!(drawn(&mut app), ([255, 0, 0, 255], 64 * 16 * 4));
        let texture = app.world().resource::<PertUiTexture>();
        assert_eq!(texture.uploaded_revision(), revision);
        let diagnostics = app.world().resource::<PertUiDiagnostics>();
        assert_eq!(diagnostics.last_error(), None);
    }

    #[test]
    #[ignore = "requires a GPU"]
    fn the_cpu_draws_when_it_is_chosen() {
        let mut app = app(UiRenderer::Cpu);
        mount(&mut app, pert_ui::Color::ACCENT);
        app.update();
        assert!(!app.world().contains_resource::<PertUiGpuPresenter>());
        #[cfg(feature = "cpu")]
        assert!(app.world().resource::<PertUiTexture>().image().is_some());
    }
}
