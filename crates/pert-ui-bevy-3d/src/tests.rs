use crate::{
    PertUiSolidPlugin, SolidCanvas, SolidDiagnostics, SolidLayout, SolidPointer, SolidStats,
    SolidUi, SolidWidget, material::SolidMaterial, sync::SolidPiece,
};
use bevy_app::App;
use bevy_asset::{AssetApp, AssetPlugin, Assets};
use bevy_camera::visibility::VisibilityPlugin;
use bevy_ecs::{
    hierarchy::ChildOf,
    name::Name,
    prelude::{Entity, With},
    system::RunSystemOnce,
};
use bevy_image::Image;
use bevy_math::{Dir3, Quat, Vec3};
use bevy_mesh::{Mesh, Mesh3d};
use bevy_pbr::{Material, MeshMaterial3d};
use bevy_shape::Ray3d;
use bevy_transform::{
    TransformPlugin,
    components::{GlobalTransform, Transform},
};
use pert_ui::{
    ApplicationError, FontData, FontSource, Gradient, Parameter, ParameterHost, ParameterId,
    ParameterSpec, PointerButton, PointerDispatch, PointerKind, Runtime, RuntimeError, Select,
    Slider,
    component::{
        ColorRole, Component, DrawError, Length, Painter, Point, Rect, Size, StrokeStyle,
        UpdateContext,
    },
    prelude::{Align, Button, Column, Container, Element, IntoElement, Label, Signal},
};
use pert_ui_bevy::PertUiHost;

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

fn show(host: PertUiHost) -> App {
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
    .insert_non_send(SolidUi::new(host));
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
