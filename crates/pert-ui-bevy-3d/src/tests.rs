use crate::{
    PertUiSolidPlugin, SolidCamera, SolidCanvas, SolidDiagnostics, SolidInputState, SolidLayout,
    SolidPointer, SolidStats, SolidUi, SolidWidget,
    form::Corners,
    input::Hud,
    keyboard::Composition,
    material::SolidMaterial,
    sync::{Rise, SolidPiece},
};
use bevy_app::App;
use bevy_asset::{AssetApp, AssetEvent, AssetPlugin, Assets, Handle};
use bevy_camera::{
    Camera, CameraProjection, PerspectiveProjection, RenderTarget, RenderTargetInfo, Viewport,
    primitives::Aabb,
    visibility::{Visibility, VisibilityPlugin},
};
use bevy_ecs::{
    hierarchy::ChildOf,
    message::Messages,
    name::Name,
    prelude::{Entity, With},
    system::RunSystemOnce,
};
use bevy_image::Image;
use bevy_input::{
    ButtonState,
    keyboard::{Key, KeyCode as BevyKey, KeyboardInput},
    mouse::{MouseButton, MouseButtonInput},
    touch::{TouchInput, TouchPhase},
};
use bevy_math::{Dir3, Quat, UVec2, Vec2, Vec3};
use bevy_mesh::{Mesh, Mesh3d};
use bevy_pbr::{Material, MeshMaterial3d};
use bevy_shape::Ray3d;
use bevy_transform::{
    TransformPlugin,
    components::{GlobalTransform, Transform},
};
use bevy_window::{CursorIcon, Ime, PrimaryWindow, Window, WindowFocused};
use pert_ui::host::HostIntegration;
use pert_ui::{
    ApplicationError, FontData, FontSource, Gradient, InputOutcome, Parameter, ParameterHost,
    ParameterId, ParameterSpec, PointerButton, PointerDispatch, PointerKind, Runtime, RuntimeError,
    Select, Slider,
    component::{
        ColorRole, Component, DrawError, Length, Painter, Point, Rect, Size, StrokeStyle,
        UpdateContext,
    },
    prelude::{Align, Button, Column, Container, Element, IntoElement, Label, Signal},
};
use pert_ui_bevy::{PertUiExternalTextures, PertUiHost, TextureUpdate};
use pert_ui_scene::DrawCommand;

const PRESS: PointerKind = PointerKind::Press(PointerButton::Primary);
const RELEASE: PointerKind = PointerKind::Release(PointerButton::Primary);

fn fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(include_bytes!(
            "../../../examples/assets/fonts/ChakraPetch-Medium.ttf"
        )),
        FontData::from_static(include_bytes!(
            "../../../examples/assets/fonts/ShareTechMono-Regular.ttf"
        )),
    )
    .unwrap()
}

/// What the interface of the tests changes. Without it the slider is disabled.
struct Model {
    clicks: Signal<i64>,
    label: Signal<String>,
    level: Parameter<f32>,
    _level_host: ParameterHost<f32>,
}

fn describe(ui: &mut Runtime) -> (Element, Model) {
    let clicks = ui.signal(0_i64);
    let label = ui.signal(String::from("Ready"));
    let id = ParameterId::new(1, 1, "level").unwrap();
    let spec = ParameterSpec::new("Level", 0.0, 100.0, 20.0).unwrap();
    let (level, level_host) = ui.parameter(id, spec).unwrap();
    let voice = ui.signal(0_u8);
    let voices = [(0, "Warm"), (1, "Bright"), (2, "Tape")];
    let choices = voices.map(|(value, name)| pert_ui::Choice::new(value, name));
    let count = clicks.clone();
    let rows = Column::new([
        Label::new(label.clone()).key("label"),
        Slider::new(level.clone()).key("slider"),
        Select::new(ui, voice, choices).unwrap().key("voice"),
        Button::new("Add", move |_| count.set(count.get()? + 1)).key("add"),
    ]);
    let rows = rows.align(Align::Stretch).gap(12).key("rows");
    let panel = Container::new(rows)
        .background_paint_role(pert_ui::PaintRole::PanelBackground)
        .border_role(ColorRole::PanelBorder)
        .padding(16)
        .key("panel");
    let model = Model {
        clicks,
        label,
        level,
        _level_host: level_host,
    };
    (panel, model)
}

/// An app with the interface on a canvas that is turned away and moved.
fn app() -> (App, Model) {
    let mut host = PertUiHost::new(fonts());
    host.sync_viewport(400, 300, 1.0).unwrap();
    let (tree, model) = describe(host.runtime_mut());
    host.mount_tree(tree).unwrap();
    (show(host), model)
}

fn show(ui: impl Into<SolidUi>) -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy_app::TaskPoolPlugin::default(),
        AssetPlugin::default(),
        TransformPlugin,
        VisibilityPlugin,
        bevy_time::TimePlugin,
        PertUiSolidPlugin,
    ))
    .init_asset::<Mesh>()
    .init_asset::<bevy_mesh::skinning::SkinnedMeshInverseBindposes>()
    .init_asset::<Image>()
    .insert_non_send(ui.into());
    let canvas = Transform::from_xyz(3.0, -2.0, 1.0)
        .with_rotation(Quat::from_rotation_y(-0.6) * Quat::from_rotation_x(0.4))
        .with_scale(Vec3::splat(0.01));
    app.world_mut().spawn((SolidCanvas, canvas));
    // Bounds are known the frame after a mesh is new.
    app.update();
    app.update();
    app
}

fn stats(app: &App) -> SolidStats {
    assert_eq!(
        app.world().resource::<SolidDiagnostics>().last_error(),
        None
    );
    *app.world().resource::<SolidStats>()
}

fn widget(app: &mut App, key: &str) -> Entity {
    let mut names = app
        .world_mut()
        .query_filtered::<(Entity, &Name), With<SolidWidget>>();
    let named: Vec<_> = names
        .iter(app.world())
        .filter(|(_, name)| name.as_str() == key)
        .collect();
    let [(entity, _)] = named[..] else {
        panic!("{} components are named {key}", named.len());
    };
    entity
}

/// Sends an event along a ray that meets the plane of a component at `place`, in
/// its own space. The ray is not at right angles to the plane.
fn point(app: &mut App, key: &str, place: Vec3, kind: PointerKind) -> Option<PointerDispatch> {
    let entity = widget(app, key);
    let transform = *app.world().get::<GlobalTransform>(entity).unwrap();
    let target = transform.transform_point(place);
    let eye = target + transform.rotation() * Vec3::new(0.3, 0.2, 6.0);
    let ray = Ray3d::new(eye, Dir3::new(target - eye).unwrap());
    let send = move |mut pointer: SolidPointer| pointer.dispatch(ray, kind);
    let outcome = app.world_mut().run_system_once(send).unwrap().unwrap();
    app.update();
    outcome
}

/// Heights of the pieces of a component, from the lowest.
fn heights(app: &mut App, key: &str) -> Vec<f32> {
    let parent = widget(app, key);
    let mut pieces = app
        .world_mut()
        .query_filtered::<(&ChildOf, &Transform), With<SolidPiece>>();
    let mut found: Vec<f32> = pieces
        .iter(app.world())
        .filter(|(child, _)| child.parent() == parent)
        .map(|(_, transform)| transform.translation.z)
        .collect();
    found.sort_unstable_by(f32::total_cmp);
    found
}

#[test]
fn components_are_entities_below_their_parents() {
    let (mut app, _model) = app();
    let (panel, rows) = (widget(&mut app, "panel"), widget(&mut app, "rows"));
    let add = widget(&mut app, "add");
    let parent = |entity| app.world().get::<ChildOf>(entity).unwrap().parent();
    assert_eq!(parent(rows), panel);
    assert_eq!(parent(add), rows);
    assert!(app.world().get::<SolidCanvas>(parent(panel)).is_some());
    let stats = stats(&app);
    assert!(stats.pieces() > 5, "{stats:?}");
    assert_eq!(stats.unsupported(), 0);
}

#[test]
fn a_static_interface_costs_no_update() {
    let (mut app, _model) = app();
    let before = stats(&app);
    app.update();
    app.update();
    assert_eq!(stats(&app), before);
}

#[test]
fn only_what_differs_is_changed() {
    let (mut app, model) = app();
    let before = stats(&app);
    model.label.set("Going".into()).unwrap();
    app.update();
    let after = stats(&app);
    assert_eq!(after.updates(), before.updates() + 1);
    assert_eq!((after.spawned(), after.removed()), (0, 0));
    assert_eq!(after.reshaped(), 1, "{after:?}");
}

#[test]
fn text_lies_on_its_button_and_a_border_does_not_float_above_the_content() {
    let (mut app, _model) = app();
    let label = heights(&mut app, "label");
    let button = heights(&mut app, "add");
    let panel = heights(&mut app, "panel");
    let [plate, text] = button[..] else {
        panic!("a button is a plate with a text: {button:?}");
    };
    assert!(text > plate);
    // The border rises from the plate of the panel, as its text does.
    assert!(panel.last() < label.first(), "{panel:?} and {label:?}");
}

#[test]
fn a_ray_clicks_the_button_it_hits_on_a_turned_canvas() {
    let (mut app, model) = app();
    let on_button = Vec3::new(60.0, -10.0, 12.0);
    assert!(
        point(&mut app, "add", on_button, PointerKind::Move)
            .unwrap()
            .claimed_by_ui
    );
    point(&mut app, "add", on_button, PRESS);
    assert_eq!(model.clicks.get().unwrap(), 0);
    point(&mut app, "add", on_button, RELEASE);
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn a_ray_beside_the_interface_belongs_to_the_scene() {
    let (mut app, model) = app();
    let beside = Vec3::new(-900.0, 40.0, 0.0);
    assert_eq!(point(&mut app, "add", beside, PRESS), None);
    point(&mut app, "add", beside, RELEASE);
    assert_eq!(model.clicks.get().unwrap(), 0);
}

#[test]
fn a_drag_goes_on_outside_the_interface() {
    let (mut app, model) = app();
    let level = || model.level.snapshot().get().unwrap().effective;
    let handle = Vec3::new(80.0, -10.0, 8.0);
    point(&mut app, "slider", handle, PointerKind::Move);
    point(&mut app, "slider", handle, PRESS);
    let outside = Vec3::new(2_000.0, -700.0, 8.0);
    assert!(point(&mut app, "slider", outside, PointerKind::Move).is_some());
    assert!((level() - 100.0).abs() < 0.01, "{}", level());
    point(&mut app, "slider", outside, RELEASE);
    assert_eq!(point(&mut app, "slider", outside, PointerKind::Move), None);
}

#[test]
fn assets_that_are_no_longer_shown_are_freed() {
    let (mut app, model) = app();
    let count = |app: &App| {
        let world = app.world();
        (
            world.resource::<Assets<Mesh>>().len(),
            world.resource::<Assets<SolidMaterial>>().len(),
            world.resource::<Assets<Image>>().len(),
        )
    };
    let before = count(&app);
    for number in 0..20 {
        model.label.set(format!("Take {number}")).unwrap();
        app.update();
    }
    model.label.set("Ready".into()).unwrap();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(count(&app), before);
}

#[test]
fn a_popup_lies_above_everything_else() {
    let (mut app, _model) = app();
    let top = |app: &mut App| {
        let mut pieces = app
            .world_mut()
            .query_filtered::<&Transform, (With<SolidPiece>, With<Mesh3d>)>();
        let heights = pieces.iter(app.world()).map(|place| place.translation.z);
        heights.fold(0.0, f32::max)
    };
    let closed = top(&mut app);
    let anchor = Vec3::new(60.0, -10.0, 10.0);
    for kind in [PointerKind::Move, PRESS, RELEASE] {
        point(&mut app, "voice", anchor, kind);
    }
    app.update();
    assert!(top(&mut app) > closed + 20.0);
    stats(&app);
}

#[test]
fn spread_pulls_the_layers_apart_without_painting() {
    let (mut app, _model) = app();
    let before = heights(&mut app, "add");
    let revision = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.host().revision()
    };
    let painted = revision(&app);
    app.insert_resource(SolidLayout::default().with_spread(10.0));
    app.update();
    let after = heights(&mut app, "add");
    assert!(after[0] > before[0] + 9.0, "{before:?} to {after:?}");
    assert_eq!(revision(&app), painted);
    assert!(SolidLayout::default().with_spread(f32::NAN).spread() == 0.0);
}

#[test]
fn another_canvas_gets_the_interface() {
    let (mut app, _model) = app();
    let mut canvases = app
        .world_mut()
        .query_filtered::<Entity, With<SolidCanvas>>();
    let old = canvases.single(app.world()).unwrap();
    let pieces = stats(&app).pieces();
    app.world_mut().despawn(old);
    app.update();
    let new = app.world_mut().spawn(SolidCanvas).id();
    app.update();
    assert_eq!(stats(&app).spawned(), pieces);
    let panel = widget(&mut app, "panel");
    assert_eq!(app.world().get::<ChildOf>(panel).unwrap().parent(), new);
}

/// A disc with a line around it, and a square that glows in the middle.
struct Drawing;

impl Component for Drawing {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        let disc = Rect::new(10.0, 10.0, 80.0, 80.0)?;
        p.fill_ellipse(disc, color)?;
        p.stroke_ellipse(disc, StrokeStyle::new(Length::from_u16(2)), color)?;
        let stops = [(0.0, color), (1.0, color.scale_alpha(0.1)?)];
        let middle = Point::new(150.0, 50.0)?;
        let glow = Gradient::radial(middle, Size::new(40.0, 40.0)?, 0.0, stops)
            .map_err(|error| RuntimeError::from(ApplicationError::new(error)))?;
        p.fill_rect(Rect::new(110.0, 10.0, 80.0, 80.0)?, glow);
        Ok(())
    }
}

fn drawing() -> App {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("drawing", Drawing)).unwrap();
    show(host)
}

#[test]
fn a_filled_path_is_not_mistaken_for_its_outline() {
    let mut app = drawing();
    assert_eq!(stats(&app).unsupported(), 0);
    let mut looks = app.world_mut().query::<&MeshMaterial3d<SolidMaterial>>();
    let materials = app.world().resource::<Assets<SolidMaterial>>();
    let pictures: Vec<_> = looks
        .iter(app.world())
        .filter_map(|look| materials.get(look)?.picture.clone())
        .collect();
    assert_eq!(pictures.len(), 2);
    assert_ne!(pictures[0], pictures[1]);
}

/// Drops of glass on each other, as pictures and as solids.
struct Glass;

impl Component for Glass {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary).scale_alpha(0.5)?;
        for inset in [10.0, 20.0] {
            let area = Rect::new(inset, inset, 100.0 - inset, 100.0 - inset)?;
            p.fill_ellipse(area, color)?;
            p.fill_rect(area, color);
        }
        Ok(())
    }
}

#[test]
fn blended_things_are_drawn_from_the_bottom() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("glass", Glass)).unwrap();
    let mut app = show(host);
    let mut pieces = app
        .world_mut()
        .query::<(&Transform, &MeshMaterial3d<SolidMaterial>)>();
    let materials = app.world().resource::<Assets<SolidMaterial>>();
    let mut orders: Vec<(f32, f32)> = pieces
        .iter(app.world())
        .map(|(place, look)| {
            (
                place.translation.z,
                materials.get(look).unwrap().depth_bias(),
            )
        })
        .collect();
    orders.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(orders.len(), 4);
    // Further apart than any two places in the interface.
    let apart = orders.array_windows().map(|[low, high]| high.1 - low.1);
    assert!(
        apart.min_by(f32::total_cmp).unwrap() > 200.0 * 0.01,
        "{orders:?}"
    );
}

/// A window with a camera that looks straight at the canvas, and `ui` in it.
fn seen(ui: SolidUi) -> (App, Entity) {
    let mut app = show(ui);
    let world = app.world_mut();
    let window = Window {
        resolution: (800, 600).into(),
        ..Window::default()
    };
    let window = world.spawn((window, PrimaryWindow)).id();
    let mut camera = Camera::default();
    camera.computed.target_info = Some(RenderTargetInfo {
        physical_size: UVec2::new(800, 600),
        scale_factor: 1.0,
    });
    let lens = PerspectiveProjection {
        aspect_ratio: 800.0 / 600.0,
        ..PerspectiveProjection::default()
    };
    camera.computed.clip_from_view = lens.get_clip_from_view();
    let mut canvases = world.query_filtered::<Entity, With<SolidCanvas>>();
    let canvas = canvases.single(world).unwrap();
    // The interface is 4 by 3 units.
    let place = Transform::from_xyz(-2.0, 1.5, 0.0).with_scale(Vec3::splat(0.01));
    world.entity_mut(canvas).insert(place);
    world.spawn((
        SolidCamera,
        camera,
        RenderTarget::default(),
        Transform::from_xyz(0.0, 0.0, 6.0),
    ));
    app.update();
    app.update();
    (app, window)
}

/// Puts the mouse over the middle of a component.
fn aim(app: &mut App, window: Entity, key: &str) {
    let entity = widget(app, key);
    let world = app.world_mut();
    let id = world.get::<SolidWidget>(entity).unwrap().id;
    let area = world.non_send::<SolidUi>().tree.get(id).unwrap().area;
    let place = *world.get::<GlobalTransform>(entity).unwrap();
    let target = place.transform_point(Vec3::new(area[2] / 2.0, area[3] / -2.0, 8.0));
    let mut cameras = world.query::<(&Camera, &GlobalTransform)>();
    let (camera, eye) = cameras.single(world).unwrap();
    let at = camera.world_to_viewport(eye, target).unwrap();
    let mut window = world.get_mut::<Window>(window).unwrap();
    window.set_cursor_position(Some(at));
}

fn mouse(app: &mut App, window: Entity, state: ButtonState) {
    let button = MouseButton::Left;
    app.world_mut().write_message(MouseButtonInput {
        button,
        state,
        window,
    });
}

fn key(app: &mut App, window: Entity, code: BevyKey, logical: Key, state: ButtonState) {
    let text = match &logical {
        Key::Character(text) => Some(text.clone()),
        _ => None,
    };
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: logical,
        state,
        text,
        repeat: false,
        window,
    });
}

fn input_state(app: &App) -> SolidInputState {
    *app.world().resource::<SolidInputState>()
}

/// A text field beside the ordinary test interface.
fn typing() -> (App, Entity, Signal<String>, Model) {
    let mut host = PertUiHost::new(fonts());
    host.sync_viewport(400, 300, 1.0).unwrap();
    let (tree, model) = describe(host.runtime_mut());
    let text = host.runtime().signal(String::new());
    let field = pert_ui::TextField::new(text.clone()).key("field");
    // The rest of the window lets the pointer through.
    let both = Column::new([field, tree]).align(Align::Start);
    let both = both.key("both").with_pass_through(true);
    host.mount_tree(both).unwrap();
    let (app, window) = seen(SolidUi::new(host));
    (app, window, text, model)
}

fn click(app: &mut App, window: Entity, key: &str) {
    aim(app, window, key);
    mouse(app, window, ButtonState::Pressed);
    app.update();
    mouse(app, window, ButtonState::Released);
    app.update();
}

#[test]
fn a_camera_brings_the_mouse_of_its_window() {
    let (mut app, window, _, model) = typing();
    assert!(!input_state(&app).wants_pointer());
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
    assert!(input_state(&app).wants_pointer());
    assert!(app.world().get::<CursorIcon>(window).is_some());
    stats(&app);
}

#[test]
fn a_press_beside_the_interface_belongs_to_the_application_until_release() {
    let (mut app, window, _, model) = typing();
    click(&mut app, window, "field");
    assert!(input_state(&app).wants_keyboard());
    let mut place = app.world_mut().get_mut::<Window>(window).unwrap();
    place.set_cursor_position(Some(Vec2::new(2.0, 2.0)));
    mouse(&mut app, window, ButtonState::Pressed);
    app.update();
    assert!(!input_state(&app).wants_keyboard());
    aim(&mut app, window, "add");
    app.update();
    assert!(!input_state(&app).wants_pointer());
    mouse(&mut app, window, ButtonState::Released);
    app.update();
    assert_eq!(model.clicks.get().unwrap(), 0);
    app.update();
    assert!(input_state(&app).wants_pointer());
}

#[test]
fn keys_and_shortcuts_reach_the_field_that_was_clicked() {
    use ButtonState::{Pressed, Released};
    let (mut app, window, text, _model) = typing();
    let (a, b) = (Key::Character("a".into()), Key::Character("b".into()));
    // Nothing has the keyboard yet.
    key(&mut app, window, BevyKey::KeyA, a.clone(), Pressed);
    key(&mut app, window, BevyKey::KeyA, a.clone(), Released);
    app.update();
    click(&mut app, window, "field");
    assert!(input_state(&app).text_input_active());
    assert!(app.world().get::<Window>(window).unwrap().ime_enabled);
    for (code, logical) in [(BevyKey::KeyA, a.clone()), (BevyKey::KeyB, b.clone())] {
        key(&mut app, window, code, logical.clone(), Pressed);
        key(&mut app, window, code, logical, Released);
    }
    app.update();
    assert_eq!(text.get().unwrap(), "ab");
    // Selects everything, so that the next letter replaces it.
    key(
        &mut app,
        window,
        BevyKey::ControlLeft,
        Key::Control,
        Pressed,
    );
    app.update();
    key(&mut app, window, BevyKey::KeyA, a.clone(), Pressed);
    key(&mut app, window, BevyKey::KeyA, a, Released);
    key(
        &mut app,
        window,
        BevyKey::ControlLeft,
        Key::Control,
        Released,
    );
    app.update();
    key(&mut app, window, BevyKey::KeyB, b, Pressed);
    app.update();
    assert_eq!(text.get().unwrap(), "b");
    stats(&app);
}

#[test]
fn keys_of_another_window_are_not_for_the_interface() {
    let (mut app, window, text, _model) = typing();
    click(&mut app, window, "field");
    let other = app.world_mut().spawn(Window::default()).id();
    let letter = Key::Character("a".into());
    key(&mut app, other, BevyKey::KeyA, letter, ButtonState::Pressed);
    app.update();
    assert_eq!(text.get().unwrap(), "");
}

#[test]
fn an_input_method_composes_and_commits() {
    let (mut app, window, text, _model) = typing();
    click(&mut app, window, "field");
    let preedit = |value: &str| Ime::Preedit {
        window,
        value: value.into(),
        cursor: Some((value.len(), value.len())),
    };
    app.world_mut().write_message(preedit("に"));
    app.update();
    assert_eq!(text.get().unwrap(), "");
    app.world_mut().write_message(preedit(""));
    app.world_mut().write_message(Ime::Commit {
        window,
        value: "日".into(),
    });
    app.update();
    assert_eq!(text.get().unwrap(), "日");
    stats(&app);
}

#[test]
fn a_composition_that_lost_its_field_is_reset() {
    let (mut app, window, text, _model) = typing();
    click(&mut app, window, "field");
    app.world_mut().write_message(Ime::Preedit {
        window,
        value: "に".into(),
        cursor: None,
    });
    app.update();
    let mut place = app.world_mut().get_mut::<Window>(window).unwrap();
    place.set_cursor_position(Some(Vec2::new(2.0, 2.0)));
    mouse(&mut app, window, ButtonState::Pressed);
    app.update();
    assert!(!app.world().get::<Window>(window).unwrap().ime_enabled);
    // What the input method had is not for the next field.
    click(&mut app, window, "field");
    app.world_mut().write_message(Ime::Commit {
        window,
        value: "に".into(),
    });
    app.update();
    assert_eq!(text.get().unwrap(), "");
    app.world_mut().write_message(Ime::Disabled { window });
    app.world_mut().write_message(Ime::Commit {
        window,
        value: "日".into(),
    });
    app.update();
    assert_eq!(text.get().unwrap(), "日");
}

#[test]
fn a_drag_that_leaves_does_not_lock_the_pointer() {
    let (mut app, model) = app();
    let handle = Vec3::new(80.0, -10.0, 8.0);
    point(&mut app, "slider", handle, PointerKind::Move);
    point(&mut app, "slider", handle, PRESS);
    let leave = |mut pointer: SolidPointer| pointer.leave();
    app.world_mut().run_system_once(leave).unwrap().unwrap();
    let before = model.level.snapshot().get().unwrap().effective;
    let further = Vec3::new(20.0, -10.0, 8.0);
    point(&mut app, "slider", further, PointerKind::Move);
    let after = model.level.snapshot().get().unwrap().effective;
    assert!((after - before).abs() < 0.01, "{before} to {after}");
    let on_button = Vec3::new(60.0, -10.0, 12.0);
    for kind in [PointerKind::Move, PRESS, RELEASE] {
        point(&mut app, "add", on_button, kind);
    }
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn a_drag_lasts_until_the_last_button_is_released() {
    let (mut app, _model) = app();
    let (handle, outside) = (Vec3::new(80.0, -10.0, 8.0), Vec3::new(2_000.0, -700.0, 8.0));
    let other = PointerButton::Secondary;
    point(&mut app, "slider", handle, PointerKind::Move);
    point(&mut app, "slider", handle, PRESS);
    point(&mut app, "slider", handle, PointerKind::Press(other));
    point(&mut app, "slider", handle, RELEASE);
    let claimed = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.host()
            .runtime()
            .interaction_state()
            .pointer_buttons_claimed
    };
    if claimed(&app) {
        assert!(point(&mut app, "slider", outside, PointerKind::Release(other)).is_some());
    }
    assert!(!claimed(&app));
}

#[test]
fn a_button_rests_after_a_drag_that_ended_beside_it() {
    let (mut app, model) = app();
    let on_button = Vec3::new(60.0, -10.0, 12.0);
    let outside = Vec3::new(2_000.0, -700.0, 8.0);
    point(&mut app, "add", on_button, PointerKind::Move);
    let entity = widget(&mut app, "add");
    let target = |app: &App| app.world().get::<SolidWidget>(entity).unwrap().lift_target;
    assert!(target(&app) > 0.0);
    point(&mut app, "add", on_button, PRESS);
    assert!(target(&app) < 0.0);
    point(&mut app, "add", outside, RELEASE);
    assert_eq!(target(&app), 0.0);
    assert_eq!(model.clicks.get().unwrap(), 0);
}

#[test]
fn nothing_is_left_without_a_canvas() {
    let (mut app, _model) = app();
    let second = app.world_mut().spawn(SolidCanvas).id();
    app.update();
    let count = |app: &mut App| {
        let mut pieces = app.world_mut().query::<&SolidPiece>();
        pieces.iter(app.world()).count()
    };
    assert_eq!(count(&mut app), 0);
    assert_eq!(stats(&app).pieces(), 0);
    app.world_mut().despawn(second);
    app.update();
    assert!(count(&mut app) > 5);
}

#[test]
fn another_interface_replaces_the_old_one_at_the_same_revision() {
    let mut app = drawing();
    let revision = |app: &App| app.world().non_send::<SolidUi>().host().revision();
    let before = revision(&app);
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("glass", Glass)).unwrap();
    app.insert_non_send(SolidUi::new(host));
    app.update();
    assert_eq!(revision(&app), before);
    widget(&mut app, "glass");
    assert_eq!(stats(&app).pieces(), 4);
}

#[test]
fn a_component_has_an_entity_to_put_things_on() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    let id = host.mount_tree(Element::new("glass", Glass)).unwrap();
    let mut app = show(host);
    let entity = widget(&mut app, "glass");
    let ui = app.world().non_send::<SolidUi>();
    assert_eq!(ui.entity(&id), Some(entity));
    let area = ui.area(&id).unwrap();
    assert_eq!((area.x, area.y), (200.0, 100.0));
    assert!(area.z > 0.0);
}

#[test]
fn the_same_text_in_two_colors_is_one_picture() {
    let mut host = PertUiHost::new(fonts());
    host.sync_viewport(200, 100, 1.0).unwrap();
    let label = |key: &'static str, role| Label::new("Same").color_role(role).key(key);
    let rows = [
        label("one", ColorRole::Primary),
        label("two", ColorRole::Warning),
    ];
    host.mount_tree(Column::new(rows).key("rows")).unwrap();
    let app = show(host);
    let world = app.world();
    assert_eq!(world.resource::<Assets<SolidMaterial>>().len(), 2);
    let images = world.resource::<Assets<Image>>();
    assert_eq!(images.len(), 1);
    // Bevy uploads it again if it replaces the render device.
    assert!(images.iter().all(|(_, image)| image.data.is_some()));
    let kept = |image: &Image| {
        let usage = image.asset_usage;
        usage.contains(bevy_asset::RenderAssetUsages::MAIN_WORLD)
    };
    assert!(images.iter().all(|(_, image)| kept(image)));
}

/// Squares in the corners of a rounded clip and in its middle.
struct Rounded;

impl Component for Rounded {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        let area = Rect::new(0.0, 0.0, 100.0, 100.0)?;
        let shape = pert_ui::Shape::rounded(Length::from_u16(30));
        let corner = Rect::new(0.0, 0.0, 20.0, 20.0)?;
        let middle = Rect::new(40.0, 40.0, 20.0, 20.0)?;
        p.with_shape_clip(area, shape, |p| {
            p.fill_ellipse(corner, color)?;
            p.fill_ellipse(middle, color)
        })
    }
}

#[test]
fn a_rounded_clip_is_only_paid_for_in_its_corners() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("rounded", Rounded)).unwrap();
    let mut app = show(host);
    assert_eq!(stats(&app).unsupported(), 0);
    let mut looks = app
        .world_mut()
        .query::<(&Transform, &MeshMaterial3d<SolidMaterial>)>();
    let materials = app.world().resource::<Assets<SolidMaterial>>();
    let mut rounds: Vec<(f32, u32)> = looks
        .iter(app.world())
        .map(|(place, look)| (place.translation.x, materials.get(look).unwrap().rounds()))
        .collect();
    rounds.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let counts: Vec<u32> = rounds.into_iter().map(|(_, count)| count).collect();
    assert_eq!(counts, [1, 0]);
}

/// Shows nothing, and counts presses.
struct Bare(Signal<i64>);

impl Component for Bare {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn pointer_input(
        &mut self,
        _: &mut pert_ui::EventContext,
        event: pert_ui::PointerEvent,
    ) -> Result<InputOutcome, RuntimeError> {
        if event.kind() == PRESS {
            self.0.set(self.0.get()? + 1)?;
        }
        Ok(InputOutcome::Handled)
    }
}

#[test]
fn a_component_without_anything_to_see_gets_the_pointer() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    let presses = host.runtime().signal(0_i64);
    host.mount_tree(Element::new("bare", Bare(presses.clone())))
        .unwrap();
    let mut app = show(host);
    assert_eq!(stats(&app).pieces(), 0);
    let hit = point(&mut app, "bare", Vec3::new(50.0, -50.0, 0.0), PRESS);
    assert!(hit.unwrap().claimed_by_ui);
    assert_eq!(presses.get().unwrap(), 1);
}

/// A box with a dark shadow and a bright one.
struct Glowing;

impl Component for Glowing {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let light = p.color(ColorRole::Primary);
        let dark = pert_ui::Color::from_linear(0.0, 0.0, 0.0, 0.5)?;
        let area = Rect::new(40.0, 40.0, 20.0, 20.0)?;
        let blur = pert_ui::Shadow::new(Length::from_u16(12));
        let shape = pert_ui::Shape::default();
        p.shadow_shape(area, shape, blur, dark);
        p.shadow_shape(area, shape, blur, light);
        p.fill_rect(area, light);
        Ok(())
    }
}

#[test]
fn a_light_shadow_glows_around_what_casts_it() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("glowing", Glowing)).unwrap();
    let mut app = show(host);
    assert_eq!(stats(&app).unsupported(), 0);
    let [plate, glow] = heights(&mut app, "glowing")[..] else {
        panic!("the dark shadow is left to the lights");
    };
    // The box stands in its glow, not on it.
    assert!(plate < glow && glow < plate + 1.0);
    let mut bounds = app.world_mut().query::<&Aabb>();
    let widths = bounds.iter(app.world());
    let widths = widths.map(|bounds| bounds.half_extents.x * 2.0);
    assert!(widths.fold(0.0, f32::max) > 40.0);
}

/// A picture that the application owns.
struct Screen(pert_ui::ExternalTextureId);

impl Component for Screen {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let area = Rect::new(0.0, 0.0, 80.0, 60.0)?;
        p.draw_external_texture(self.0, area, pert_ui::ExternalTextureOptions::new());
        Ok(())
    }
}

#[test]
fn an_external_texture_follows_its_image() {
    let mut textures = PertUiExternalTextures::default();
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    let id = textures
        .register(Handle::default(), TextureUpdate::default())
        .unwrap();
    host.mount_tree(Element::new("screen", Screen(id))).unwrap();
    let mut app = show(host);
    // Nobody has the texture yet.
    assert_eq!((stats(&app).pieces(), stats(&app).unsupported()), (0, 1));
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    let (first, second) = (images.add(Image::default()), images.add(Image::default()));
    textures.replace(id, first.clone()).unwrap();
    app.insert_resource(textures);
    app.update();
    assert_eq!((stats(&app).pieces(), stats(&app).unsupported()), (1, 0));
    let shown = |app: &mut App| {
        let mut looks = app.world_mut().query::<&MeshMaterial3d<SolidMaterial>>();
        let look = looks.single(app.world()).unwrap();
        let materials = app.world().resource::<Assets<SolidMaterial>>();
        materials.get(look).unwrap().picture.clone()
    };
    assert_eq!(shown(&mut app), Some(first));
    // New pixels cost nothing here.
    let before = stats(&app);
    let mut textures = app.world_mut().resource_mut::<PertUiExternalTextures>();
    textures.mark_dirty(id).unwrap();
    app.update();
    assert_eq!(stats(&app), before);
    let mut textures = app.world_mut().resource_mut::<PertUiExternalTextures>();
    textures.replace(id, second.clone()).unwrap();
    app.update();
    assert_eq!(shown(&mut app), Some(second.clone()));
    // An image that is made anew has to be bound again.
    app.update();
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    images.insert(&second, Image::default()).unwrap();
    app.world_mut()
        .resource_mut::<Messages<AssetEvent<SolidMaterial>>>()
        .clear();
    app.update();
    app.update();
    let changes = app
        .world()
        .resource::<Messages<AssetEvent<SolidMaterial>>>();
    let mut cursor = changes.get_cursor();
    let modified = |event: &AssetEvent<_>| matches!(event, AssetEvent::Modified { .. });
    assert!(cursor.read(changes).any(modified));
}

#[test]
fn another_pointer_works_while_the_mouse_is_away() {
    let (mut app, _, _, model) = typing();
    let on_button = Vec3::new(60.0, -10.0, 12.0);
    for kind in [PointerKind::Move, PRESS, RELEASE] {
        point(&mut app, "add", on_button, kind);
    }
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn an_ordinary_interface_over_the_window_comes_first() {
    let (mut app, window, text, model) = typing();
    click(&mut app, window, "field");
    let over = Hud {
        wants_pointer: true,
        wants_keyboard: true,
    };
    app.insert_resource(over);
    let letter = Key::Character("a".into());
    key(
        &mut app,
        window,
        BevyKey::KeyA,
        letter,
        ButtonState::Pressed,
    );
    click(&mut app, window, "add");
    assert_eq!(text.get().unwrap(), "");
    assert_eq!(model.clicks.get().unwrap(), 0);
    assert!(!input_state(&app).wants_pointer() && !input_state(&app).wants_keyboard());
    app.insert_resource(Hud::default());
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn a_camera_can_have_a_part_of_its_window() {
    let (mut app, window, _, model) = typing();
    let mut cameras = app.world_mut().query::<&mut Camera>();
    let mut camera = cameras.single_mut(app.world_mut()).unwrap();
    camera.viewport = Some(Viewport {
        physical_position: UVec2::new(300, 200),
        physical_size: UVec2::new(400, 300),
        ..Viewport::default()
    });
    app.update();
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
    // The input method is told a place in that part.
    click(&mut app, window, "field");
    let at = app.world().get::<Window>(window).unwrap().ime_position;
    assert!((300.0..700.0).contains(&at.x) && (200.0..500.0).contains(&at.y));
    stats(&app);
}

#[test]
fn a_button_of_the_application_stays_with_it() {
    use ButtonState::{Pressed, Released};
    let (mut app, window, _, model) = typing();
    let beside = |app: &mut App| {
        let mut place = app.world_mut().get_mut::<Window>(window).unwrap();
        place.set_cursor_position(Some(Vec2::new(2.0, 2.0)));
        mouse(app, window, Pressed);
        app.update();
    };
    beside(&mut app);
    aim(&mut app, window, "add");
    app.update();
    // Another button pressed meanwhile is part of the same drag.
    for state in [Pressed, Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window,
        });
        app.update();
        assert!(!input_state(&app).wants_pointer());
    }
    mouse(&mut app, window, Released);
    app.update();
    // The application still has to see this release.
    assert!(!input_state(&app).wants_pointer());
    app.update();
    assert!(input_state(&app).wants_pointer());
    // A window without focus may never report the release.
    beside(&mut app);
    aim(&mut app, window, "add");
    for focused in [false, true] {
        app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
        app.world_mut()
            .write_message(WindowFocused { window, focused });
        app.update();
    }
    assert!(input_state(&app).wants_pointer());
    assert_eq!(model.clicks.get().unwrap(), 0);
}

#[test]
fn a_window_that_gets_focus_back_types_where_it_did() {
    let (mut app, window, text, _model) = typing();
    click(&mut app, window, "field");
    let focus = |app: &mut App, focused| {
        app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
        app.world_mut()
            .write_message(WindowFocused { window, focused });
    };
    focus(&mut app, false);
    app.update();
    assert!(!input_state(&app).wants_keyboard());
    // Already the first key counts.
    focus(&mut app, true);
    let letter = Key::Character("a".into());
    key(
        &mut app,
        window,
        BevyKey::KeyA,
        letter,
        ButtonState::Pressed,
    );
    app.update();
    assert_eq!(text.get().unwrap(), "a");
    assert!(input_state(&app).text_input_active());
}

#[test]
fn a_hidden_canvas_is_out_of_reach() {
    let (mut app, window, text, model) = typing();
    click(&mut app, window, "field");
    let world = app.world_mut();
    let mut canvases = world.query_filtered::<Entity, With<SolidCanvas>>();
    let canvas = canvases.single(world).unwrap();
    let outer = world.spawn(Visibility::Hidden).id();
    let place = *world.get::<Transform>(canvas).unwrap();
    world.entity_mut(outer).insert(Transform::default());
    world.entity_mut(canvas).insert((ChildOf(outer), place));
    app.update();
    app.update();
    let window_state = app.world().get::<Window>(window).unwrap();
    assert!(!window_state.ime_enabled);
    let letter = Key::Character("a".into());
    key(
        &mut app,
        window,
        BevyKey::KeyA,
        letter,
        ButtonState::Pressed,
    );
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 0);
    assert_eq!(text.get().unwrap(), "");
    // Nor does it take the key that moves focus.
    key(
        &mut app,
        window,
        BevyKey::Tab,
        Key::Tab,
        ButtonState::Pressed,
    );
    app.update();
    let state = input_state(&app);
    assert!(!state.wants_pointer() && !state.wants_keyboard());
    app.world_mut()
        .entity_mut(outer)
        .insert(Visibility::Visible);
    app.update();
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn an_interface_that_goes_away_gives_the_window_back() {
    let (mut app, window, _, _model) = typing();
    click(&mut app, window, "field");
    assert!(app.world().get::<Window>(window).unwrap().ime_enabled);
    let ui = app.world_mut().remove_non_send::<SolidUi>().unwrap();
    app.update();
    assert!(!app.world().get::<Window>(window).unwrap().ime_enabled);
    let default = CursorIcon::System(bevy_window::SystemCursorIcon::Default);
    assert_eq!(app.world().get::<CursorIcon>(window), Some(&default));
    // Without a canvas there are no entities to ask for.
    let field = ui.host().runtime().focused().unwrap();
    app.insert_non_send(ui);
    app.update();
    let entity = |app: &App| app.world().non_send::<SolidUi>().entity(&field);
    assert!(entity(&app).is_some());
    app.world_mut().spawn(SolidCanvas);
    app.update();
    assert_eq!(entity(&app), None);
}

#[test]
fn a_clip_is_only_left_to_corners_that_can_do_it() {
    use pert_ui::Shape;
    let square = || Corners::new(Shape::default());
    let around = [0.0, 0.0, 100.0, 100.0];
    let round = [24.0; 4];
    assert!(square().adopt(around, around, round));
    // A low bar has no room for the corners.
    assert!(!square().adopt([0.0, 0.0, 100.0, 12.0], around, round));
    // A round corner reaches outside a cut one of the same size.
    let mut own = Corners::new(Shape::rounded(Length::from_u16(10)));
    assert!(!own.adopt(around, around, [-10.0; 4]));
    let mut own = Corners::new(Shape::rounded(Length::from_u16(20)));
    assert!(own.adopt(around, around, [-10.0; 4]));
    // Nor when its box has no room for its own size.
    let low = [0.0, 0.0, 100.0, 24.0];
    assert!(!own.adopt(low, around, [-10.0, -10.0, 0.0, 0.0]));
    // Beside the corner it would take too much, or something for nothing.
    assert!(!square().adopt([1.0, 0.0, 98.0, 100.0], around, [10.0; 4]));
    let mut own = square();
    assert!(own.adopt([1.0, 1.0, 98.0, 98.0], around, [1.0; 4]));
    assert_eq!(own, square());
    // What a cut leaves of a corner can be nothing.
    let mut own = square();
    assert!(own.adopt([1.0, 1.0, 98.0, 98.0], around, [-1.5; 4]));
    assert_eq!(own, square());
    // One corner that fits is no reason to change it when another does not.
    let mut own = square();
    assert!(!own.adopt([0.0, 0.0, 99.0, 100.0], around, round));
    assert_eq!(own, square());
}

/// A line that glows, whose shadow is not a box.
struct Lamp;

impl Component for Lamp {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let light = p.color(ColorRole::Primary);
        let points = [(40.0, 40.0), (60.0, 60.0), (80.0, 40.0)];
        let points = points.map(|(x, y)| Point::new(x, y));
        let line = pert_ui::Path::polyline(points.into_iter().collect::<Result<Vec<_>, _>>()?)?;
        let style = StrokeStyle::new(Length::from_u16(4));
        let blur = pert_ui::Shadow::new(Length::from_u16(12));
        p.shadow_path(&line, pert_ui::VectorStyle::Stroke(style), blur, light)?;
        p.stroke_path(&line, style, light)
    }
}

#[test]
fn a_blurred_line_fades_as_it_does_in_pert_ui() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("lamp", Lamp)).unwrap();
    let mut app = show(host);
    assert_eq!(stats(&app).unsupported(), 0);
    let mut looks = app
        .world_mut()
        .query::<(&SolidPiece, &MeshMaterial3d<SolidMaterial>)>();
    let materials = app.world().resource::<Assets<SolidMaterial>>();
    let looks = looks.iter(app.world());
    let mut looks: Vec<_> = looks
        .map(|(piece, look)| (piece.rise == Rise::Glow, materials.get(look).unwrap()))
        .collect();
    looks.sort_by_key(|(glow, _)| *glow);
    let [(false, line), (true, glow)] = looks[..] else {
        panic!("a line and its glow");
    };
    // Its mask holds the square root of the coverage.
    assert_eq!(glow.contrast(), -1.0);
    assert!(line.contrast() >= 0.0);
}

#[test]
fn the_first_finger_is_the_pointer() {
    let (mut app, window, _, model) = typing();
    aim(&mut app, window, "add");
    let mut state = app.world_mut().get_mut::<Window>(window).unwrap();
    let on_button = state.cursor_position().unwrap();
    state.set_cursor_position(None);
    let send = |app: &mut App, id, phase, position| {
        app.world_mut().write_message(TouchInput {
            phase,
            position,
            window,
            force: None,
            id,
        });
        app.update();
        input_state(app).wants_pointer()
    };
    let beside = Vec2::new(2.0, 2.0);
    assert!(send(&mut app, 1, TouchPhase::Started, on_button));
    // A second finger neither moves nor releases it.
    assert!(send(&mut app, 2, TouchPhase::Started, beside));
    assert!(send(&mut app, 2, TouchPhase::Ended, beside));
    assert_eq!(model.clicks.get().unwrap(), 0);
    assert!(send(&mut app, 1, TouchPhase::Ended, on_button));
    assert_eq!(model.clicks.get().unwrap(), 1);
    app.update();
    assert!(!input_state(&app).wants_pointer());
    // It can slide away or be cancelled without a click.
    send(&mut app, 1, TouchPhase::Started, on_button);
    send(&mut app, 1, TouchPhase::Moved, beside);
    send(&mut app, 1, TouchPhase::Ended, beside);
    send(&mut app, 1, TouchPhase::Started, on_button);
    send(&mut app, 1, TouchPhase::Canceled, on_button);
    assert_eq!(model.clicks.get().unwrap(), 1);
    // Beside the interface it is the application's until it is lifted.
    assert!(!send(&mut app, 1, TouchPhase::Started, beside));
    assert!(!send(&mut app, 1, TouchPhase::Moved, on_button));
    assert!(!send(&mut app, 1, TouchPhase::Ended, on_button));
    assert_eq!(model.clicks.get().unwrap(), 1);
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 2);
    stats(&app);
}

#[test]
fn a_button_that_nothing_took_is_not_held() {
    use ButtonState::{Pressed, Released};
    let (mut app, window, _, model) = typing();
    let world = app.world_mut();
    let mut canvases = world.query_filtered::<&GlobalTransform, With<SolidCanvas>>();
    // The lower right corner of the interface has nothing in it.
    let gap = canvases.single(world).unwrap();
    let gap = gap.transform_point(Vec3::new(396.0, -296.0, 0.0));
    let mut cameras = world.query::<(&Camera, &GlobalTransform)>();
    let (camera, eye) = cameras.single(world).unwrap();
    let gap = camera.world_to_viewport(eye, gap).unwrap();
    let mut state = world.get_mut::<Window>(window).unwrap();
    state.set_cursor_position(Some(gap));
    for state in [Pressed, Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Right,
            state,
            window,
        });
        app.update();
        assert!(!input_state(&app).wants_pointer());
    }
    let buttons = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.host().runtime().interaction_state()
    };
    assert!(!buttons(&app).pointer_captured);
    aim(&mut app, window, "add");
    app.update();
    app.update();
    assert!(input_state(&app).wants_pointer());
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn a_click_can_move_focus_between_windows_of_the_interface() {
    let (mut app, window, _, model) = typing();
    aim(&mut app, window, "add");
    app.update();
    // Another window with a view had the keyboard until this click.
    let other = Window {
        focused: false,
        ..Window::default()
    };
    let other = app.world_mut().spawn(other).id();
    let target = RenderTarget::Window(bevy_window::WindowRef::Entity(other));
    app.world_mut()
        .spawn((SolidCamera, Camera::default(), target));
    for (window, focused) in [(other, false), (window, true)] {
        app.world_mut()
            .write_message(WindowFocused { window, focused });
    }
    mouse(&mut app, window, ButtonState::Pressed);
    app.update();
    mouse(&mut app, window, ButtonState::Released);
    app.update();
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn an_input_method_that_is_silent_after_a_reset_still_works() {
    let (mut app, window, text, _model) = typing();
    let preedit = |value: &str| Ime::Preedit {
        window,
        value: value.into(),
        cursor: None,
    };
    let composing = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.composing.clone()
    };
    click(&mut app, window, "field");
    app.world_mut().write_message(preedit("に"));
    app.update();
    click(&mut app, window, "add");
    assert_eq!(composing(&app), Composition::Resetting);
    // It neither says that it was off nor that it is on again.
    click(&mut app, window, "field");
    app.world_mut().write_message(preedit("ひ"));
    app.world_mut().write_message(preedit(""));
    app.world_mut().write_message(Ime::Commit {
        window,
        value: "日".into(),
    });
    app.update();
    assert_eq!(text.get().unwrap(), "日");
    // Where text is, which an unfinished word changes.
    let written = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        let scene = ui.host().latest_frame().unwrap().scene();
        let masks = scene.commands().iter().filter_map(|command| match command {
            DrawCommand::DrawMask { rect, .. } => Some(rect.values()),
            _ => None,
        });
        masks.collect::<Vec<_>>()
    };
    let before = written(&app);
    // Turned off by the user in the middle of a word.
    app.world_mut().write_message(preedit("に"));
    app.update();
    assert_ne!(written(&app), before);
    app.world_mut().write_message(Ime::Disabled { window });
    app.update();
    assert_eq!(composing(&app), Composition::Idle);
    assert_eq!(written(&app), before);
}

#[test]
fn a_finger_that_is_never_lifted_does_not_lock_the_mouse() {
    let (mut app, window, _, model) = typing();
    aim(&mut app, window, "add");
    let state = app.world().get::<Window>(window).unwrap();
    let position = state.cursor_position().unwrap();
    app.world_mut().write_message(TouchInput {
        phase: TouchPhase::Started,
        position,
        window,
        force: None,
        id: 7,
    });
    app.update();
    for focused in [false, true] {
        app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
        app.world_mut()
            .write_message(WindowFocused { window, focused });
        app.update();
    }
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn an_interface_is_not_used_from_behind() {
    let (mut app, model) = app();
    let button = widget(&mut app, "add");
    let place = *app.world().get::<GlobalTransform>(button).unwrap();
    // Plates have no back, but their edges can be seen from there.
    for x in [0.2, 0.6, 1.0, 60.0] {
        let behind = place.transform_point(Vec3::new(x + 40.0, -10.0, -400.0));
        let front = place.transform_point(Vec3::new(x, -10.0, 5.0));
        let ray = Ray3d::new(behind, Dir3::new(front - behind).unwrap());
        for kind in [PointerKind::Move, PRESS, RELEASE] {
            let send = move |mut pointer: SolidPointer| pointer.dispatch(ray, kind);
            let sent = app.world_mut().run_system_once(send).unwrap();
            assert_eq!(sent.unwrap(), None);
        }
    }
    assert_eq!(model.clicks.get().unwrap(), 0);
}

/// A border that a clip leaves only the middle of.
struct Cropped;

impl Component for Cropped {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        p.with_clip(Rect::new(0.0, 30.0, 100.0, 40.0)?, |p| {
            p.fill_ellipse(Rect::new(0.0, 0.0, 100.0, 100.0)?, color)?;
            let area = Rect::new(10.0, 10.0, 80.0, 80.0)?;
            let shape = pert_ui::Shape::rounded(Length::from_u16(8));
            p.stroke_shape(area, shape, Length::from_u16(4), color)
        })
    }
}

#[test]
fn a_ray_goes_through_what_a_clip_hides() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("cropped", Cropped)).unwrap();
    let mut app = show(host);
    let mut pieces = app.world_mut().query::<(&SolidPiece, &Transform, &Aabb)>();
    let mut larger = 0;
    for (piece, place, bounds) in pieces.iter(app.world()) {
        let top = place.translation.y + bounds.half_extents.y;
        larger += usize::from(top > -29.0);
        assert!(!piece.shows(Vec3::new(50.0, -12.0, 1.0)));
        assert!(piece.shows(Vec3::new(50.0, -50.0, 1.0)));
    }
    assert_eq!(larger, 1, "the mesh of the border reaches outside the clip");
}

#[test]
fn what_happens_with_a_loss_of_focus_is_forgotten() {
    let (mut app, window, text, model) = typing();
    let focus = |app: &mut App, focused| {
        app.world_mut().get_mut::<Window>(window).unwrap().focused = focused;
        app.world_mut()
            .write_message(WindowFocused { window, focused });
    };
    // A press beside the interface that opens another window is never released.
    let mut place = app.world_mut().get_mut::<Window>(window).unwrap();
    place.set_cursor_position(Some(Vec2::new(2.0, 2.0)));
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Right,
        state: ButtonState::Pressed,
        window,
    });
    focus(&mut app, false);
    app.update();
    focus(&mut app, true);
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
    // Text that was composed before is not for the field that is clicked now.
    click(&mut app, window, "field");
    app.world_mut().write_message(Ime::Preedit {
        window,
        value: "に".into(),
        cursor: None,
    });
    app.update();
    focus(&mut app, false);
    focus(&mut app, true);
    app.world_mut().write_message(Ime::Commit {
        window,
        value: "に".into(),
    });
    app.update();
    assert_eq!(text.get().unwrap(), "");
}

#[test]
fn another_pointer_need_not_release_what_nothing_took() {
    let (mut app, _, _, _model) = typing();
    let captured = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.host().runtime().interaction_state().pointer_captured
    };
    let world = app.world_mut();
    let mut canvases = world.query_filtered::<&GlobalTransform, With<SolidCanvas>>();
    let gap = canvases.single(world).unwrap();
    let gap = gap.transform_point(Vec3::new(396.0, -296.0, 0.0));
    let ray = Ray3d::new(gap + Vec3::Z, Dir3::NEG_Z);
    let send = move |mut pointer: SolidPointer| pointer.dispatch(ray, PRESS);
    let sent = world.run_system_once(send).unwrap().unwrap();
    assert!(!sent.unwrap().claimed_by_ui);
    assert!(!captured(&app));
    let on_button = Vec3::new(20.0, -10.0, 12.0);
    let over = point(&mut app, "add", on_button, PointerKind::Move);
    assert!(over.unwrap().claimed_by_ui);
}

/// A level line, a card that is partly scrolled away, and a line over its border.
struct Lines;

impl Component for Lines {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        let color = p.color(ColorRole::Primary);
        let points = [Point::new(120.0, 20.0)?, Point::new(180.0, 20.0)?];
        let line = pert_ui::Path::polyline(points)?;
        p.stroke_path(&line, StrokeStyle::new(Length::from_u16(4)), color)?;
        let shape = pert_ui::Shape::rounded(Length::from_u16(30));
        p.with_clip(Rect::new(5.0, 0.0, 195.0, 100.0)?, |p| {
            p.fill_shape(Rect::new(0.0, 0.0, 100.0, 100.0)?, shape, color)
        })
    }
}

#[test]
fn a_level_line_shows_and_a_clip_keeps_the_curve_it_goes_through() {
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("lines", Lines)).unwrap();
    let mut app = show(host);
    let mut bounds = app.world_mut().query_filtered::<&Aabb, With<SolidPiece>>();
    let bounds = bounds.iter(app.world());
    let mut widths: Vec<f32> = bounds.map(|bounds| bounds.half_extents.x * 2.0).collect();
    widths.sort_unstable_by(f32::total_cmp);
    let [line, card] = widths[..] else {
        panic!("a line and a card, not {widths:?}");
    };
    assert!((60.0..70.0).contains(&line), "{line}");
    // Its whole form is there, and the shader takes away what is outside the clip.
    assert!((card - 100.0).abs() < 0.1, "{card}");
}

#[test]
fn a_picture_over_a_border_lies_on_it() {
    let shape = pert_ui::Shape::default();
    let framed = move |p: &mut Painter| -> Result<(), DrawError> {
        let light = p.color(ColorRole::Primary);
        let style = pert_ui::ShapeStyle::fill(light);
        let style = style.with_border(Length::from_u16(4), p.color(ColorRole::Warning));
        p.draw_shape(Rect::new(50.0, 10.0, 100.0, 80.0)?, shape, style)?;
        p.fill_ellipse(Rect::new(40.0, 40.0, 20.0, 20.0)?, light)
    };
    let mut host = PertUiHost::new(FontSource::none());
    host.sync_viewport(200, 100, 1.0).unwrap();
    host.mount_tree(Element::new("drawn", Drawn(framed)))
        .unwrap();
    let mut app = show(host);
    let heights = heights(&mut app, "drawn");
    let highest = heights.last().copied().unwrap();
    // The panel is 5 high, and its border 0.8 more.
    assert!(highest > 5.8, "{heights:?}");
}

/// Something that a test draws.
struct Drawn<F>(F);

impl<F: Fn(&mut Painter) -> Result<(), DrawError> + 'static> Component for Drawn<F> {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut Painter) -> Result<(), DrawError> {
        (self.0)(p)
    }
}

#[test]
fn a_camera_that_goes_away_lets_go_of_everything() {
    let (mut app, window, _, model) = typing();
    click(&mut app, window, "field");
    aim(&mut app, window, "add");
    mouse(&mut app, window, ButtonState::Pressed);
    app.update();
    let state = |app: &App| {
        let ui = app.world().non_send::<SolidUi>();
        ui.host().runtime().interaction_state()
    };
    assert!(state(&app).pointer_buttons_claimed);
    let mut cameras = app
        .world_mut()
        .query_filtered::<Entity, With<SolidCamera>>();
    let camera = cameras.single(app.world()).unwrap();
    app.world_mut().entity_mut(camera).remove::<SolidCamera>();
    app.update();
    assert!(!state(&app).pointer_buttons_claimed && !state(&app).text_input_active);
    mouse(&mut app, window, ButtonState::Released);
    app.update();
    app.world_mut().entity_mut(camera).insert(SolidCamera);
    app.update();
    assert_eq!(model.clicks.get().unwrap(), 0);
    click(&mut app, window, "add");
    assert_eq!(model.clicks.get().unwrap(), 1);
}

#[test]
fn a_cursor_that_another_system_changes_is_set_again() {
    let (mut app, window, _, _model) = typing();
    click(&mut app, window, "field");
    let mine = app.world().get::<CursorIcon>(window).cloned().unwrap();
    let other = CursorIcon::System(bevy_window::SystemCursorIcon::Wait);
    assert_ne!(mine, other);
    app.world_mut().entity_mut(window).insert(other.clone());
    app.update();
    assert_eq!(app.world().get::<CursorIcon>(window), Some(&mine));
    // Beside the interface it is left as the other has it.
    let mut place = app.world_mut().get_mut::<Window>(window).unwrap();
    place.set_cursor_position(Some(Vec2::new(2.0, 2.0)));
    app.world_mut().entity_mut(window).insert(other.clone());
    app.update();
    assert_eq!(app.world().get::<CursorIcon>(window), Some(&other));
}
