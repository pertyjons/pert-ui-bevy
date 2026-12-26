use super::{
    Cube, Hold, Look, overlay,
    panels::{PANEL, Panels, Setting},
    rate::Count,
    shape::{Face, Grip, Shape, Side, into_cube, seen_at},
    theme, versions,
};
use bevy::prelude::*;
use pert_ui::{FontSource, PointerButton, PointerKind};
use pert_ui_bevy::PertUiHost;
use std::time::Duration;

fn panels() -> Panels {
    let mut panels = Panels::new().unwrap();
    panels.host.tick_now().unwrap();
    panels
}

const EYE: Vec3 = Vec3::new(0.0, 0.7, 5.4);

fn toward(point: Vec3) -> Ray3d {
    Ray3d::new(EYE, Dir3::new(point - EYE).unwrap())
}

/// Shapes from none to as bent as they get.
fn shapes() -> [Shape; 4] {
    let bent = Shape {
        twist: 1.0,
        swirl: -1.0,
        roundness: 1.0,
        pulse: 1.0,
        phase: 2.0,
    };
    let twisted = Shape {
        twist: -0.6,
        ..default()
    };
    let round = Shape {
        roundness: 1.0,
        ..default()
    };
    [Shape::default(), twisted, round, bent]
}

/// Turns `side` toward the viewer, and a little aside.
fn showing(side: Side) -> Transform {
    let turned = -f32::from(side.column()) * std::f32::consts::FRAC_PI_2 + 0.2;
    Transform::from_xyz(0.0, 0.3, 0.0)
        .with_rotation(Quat::from_rotation_x(0.2) * Quat::from_rotation_y(turned))
}

#[test]
fn a_place_is_hit_where_it_is_seen() {
    for shape in shapes() {
        for side in Side::ALL {
            let cube = showing(side);
            for place in [(0.5, 0.5), (0.3, 0.7), (0.7, 0.35)].map(Vec2::from) {
                let ray = toward(seen_at(&shape, &cube, side, place));
                let hit = shape.strike(&into_cube(&ray, &cube).unwrap()).unwrap();
                assert_eq!(hit.face, Face::Side(side), "{shape:?}");
                // The mesh cuts the corners of the bent surface a little.
                assert!(
                    hit.place.distance(place) < 0.01,
                    "{shape:?} {place} {hit:?}"
                );
            }
        }
    }
}

#[test]
fn the_far_side_is_not_hit_through_the_cube() {
    let cube = showing(Side::Shape);
    let shape = Shape::default();
    let ray = toward(seen_at(&shape, &cube, Side::Motion, Vec2::splat(0.5)));
    let hit = shape.strike(&into_cube(&ray, &cube).unwrap()).unwrap();
    assert_ne!(hit.face, Face::Side(Side::Motion));
    let past = Ray3d::new(EYE, Dir3::X);
    assert_eq!(shape.strike(&into_cube(&past, &cube).unwrap()), None);
}

#[test]
fn a_drag_goes_on_beside_the_panel() {
    let cube = showing(Side::Shape);
    let shape = Shape::default();
    let grip = Grip::new(shape, cube, Side::Shape, Vec2::splat(0.5));
    let flat = |x: f32| {
        seen_at(&shape, &cube, Side::Shape, Vec2::new(0.5, 0.5))
            + cube.rotation * Vec3::X * (x - 0.5) * 2.0
    };
    for x in [0.2, 0.8, 1.3, -0.4] {
        let place = grip.follow(&toward(flat(x))).unwrap();
        assert!(place.distance(Vec2::new(x, 0.5)) < 0.01, "{x} {place}");
    }
}

/// Where the slider of a setting is on its side. Its value takes up the last third.
fn on_slider(panels: &Panels, setting: &str, along: f32) -> (Side, Vec2) {
    let ui = panels.host.runtime();
    let row = ui.find_descendant(&panels.root, setting).unwrap().unwrap();
    let slider = ui.find_descendant(&row, "slider").unwrap().unwrap();
    let bounds = ui.bounds(&slider).unwrap().unwrap();
    let x = bounds.x() + bounds.width() * along;
    let side = Side::ALL[(x / PANEL) as usize];
    let place = Vec2::new(x % PANEL, bounds.center().y()) / PANEL;
    (side, place)
}

/// The slider bends the cube below the pointer, which must not move it back.
#[test]
fn the_twist_follows_a_drag_although_it_moves_the_panel() {
    let mut panels = panels();
    let (side, from) = on_slider(&panels, "Twist", 0.3);
    let (_, to) = on_slider(&panels, "Twist", 0.45);
    let cube = showing(side);
    let before = panels.settings.shape(0.0).unwrap();
    let grip = Grip::new(before, cube, side, from);
    let press = PointerKind::Press(PointerButton::Primary);
    panels.point(side, from, PointerKind::Move).unwrap();
    panels.point(side, from, press).unwrap();
    let ray = toward(seen_at(&before, &cube, side, to));
    let mut values = Vec::new();
    for _ in 0..4 {
        let place = grip.follow(&ray).unwrap();
        panels.point(side, place, PointerKind::Move).unwrap();
        panels.host.tick_now().unwrap();
        values.push(panels.settings.get(Setting::Twist).unwrap());
    }
    assert_ne!(values[0], 30.0);
    assert!(values.iter().all(|value| *value == values[0]), "{values:?}");
}

/// Every step gives all panels another theme.
#[test]
fn a_drag_of_the_hue_goes_on_while_the_light_follows_it() {
    let mut panels = panels();
    let (side, from) = on_slider(&panels, "Hue", 0.2);
    panels.point(side, from, PointerKind::Move).unwrap();
    let press = PointerKind::Press(PointerButton::Primary);
    panels.point(side, from, press).unwrap();
    let mut before = panels.settings.get(Setting::Hue).unwrap();
    let mut light = panels.settings.light().unwrap();
    for along in [0.3, 0.4, 0.5] {
        let (_, place) = on_slider(&panels, "Hue", along);
        panels.point(side, place, PointerKind::Move).unwrap();
        let (hue, next) = (
            panels.settings.get(Setting::Hue).unwrap(),
            panels.settings.light().unwrap(),
        );
        assert!(hue > before, "{before} {hue}");
        assert_ne!(next, light);
        next.shine(panels.host.runtime()).unwrap();
        panels.host.tick_now().unwrap();
        (before, light) = (hue, next);
    }
}

fn click(panels: &mut Panels, key: &str) {
    let ui = panels.host.runtime();
    let button = ui.find_descendant(&panels.root, key).unwrap().unwrap();
    let center = ui.bounds(&button).unwrap().unwrap().center();
    let side = Side::ALL[(center.x() / PANEL) as usize];
    let place = Vec2::new(center.x() % PANEL, center.y()) / PANEL;
    for kind in [
        PointerKind::Move,
        PointerKind::Press(PointerButton::Primary),
        PointerKind::Release(PointerButton::Primary),
    ] {
        panels.point(side, place, kind).unwrap();
    }
    panels.host.tick_now().unwrap();
}

#[test]
fn the_buttons_change_the_cube_and_reset_restores_it() {
    let mut panels = panels();
    let settings = panels.settings.clone();
    let state = || (settings.shape(0.0).unwrap(), Look::new(&settings).unwrap());
    let first = state();
    click(&mut panels, "Surprise me");
    let second = state();
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
    click(&mut panels, "Straighten");
    assert_eq!(state().0.twist, 0.0);
    click(&mut panels, "Turn around");
    assert!(settings.reversed.get().unwrap());
    click(&mut panels, "Reset everything");
    assert_eq!(state(), first);
    assert!(!settings.reversed.get().unwrap());
}

#[test]
fn the_cube_waits_while_the_pointer_is_over_a_panel() {
    let panels = panels();
    let mut cube = Cube::default();
    let mut turned_in_a_second = |hold: Hold| {
        let before = cube.turned.x;
        for _ in 0..60 {
            cube.advance(&panels.settings, &hold, 1.0 / 60.0).unwrap();
        }
        cube.turned.x - before
    };
    assert!(turned_in_a_second(Hold::Nothing) > 0.3);
    // It slows down first.
    turned_in_a_second(Hold::Over(Side::Color));
    assert_eq!(turned_in_a_second(Hold::Over(Side::Color)), 0.0);
    assert!(turned_in_a_second(Hold::Nothing) > 0.3);
}

#[test]
fn the_overlay_stays_in_the_corners_of_any_window() {
    for package in versions::PACKAGES {
        assert!(versions::version(package).is_some(), "{package}");
    }
    let mut host = PertUiHost::new(FontSource::none());
    theme::write(host.runtime()).unwrap();
    let (mut rate, overlay) = overlay(host.runtime_mut()).unwrap();
    let root = host.mount_tree(overlay).unwrap();
    for (width, height) in [(1280, 720), (500, 400)] {
        host.sync_viewport(width, height, 1.0).unwrap();
        // Numbers of any length keep the panel as it is.
        rate.count(Duration::from_secs(1)).unwrap();
        rate.count(Duration::from_millis(u64::from(height) + 500))
            .unwrap();
        host.tick_now().unwrap();
        let ui = host.runtime();
        let bounds = |key: &str| {
            let id = ui.find_descendant(&root, key).unwrap().unwrap();
            ui.bounds(&id).unwrap().unwrap()
        };
        let frames = bounds("frames");
        assert_eq!((frames.x(), frames.y()), (16.0, 16.0));
        assert_eq!(frames.width(), 174.0);
        let versions = bounds("versions");
        assert!(frames.x() + frames.width() < versions.x());
        assert_eq!(versions.x() + versions.width(), width as f32 - 16.0);
        assert_eq!(versions.y(), 16.0);
        assert!(bounds("help").y() > versions.y() + versions.height());
    }
}

#[test]
fn the_dial_reports_frame_time_even_above_its_scale() {
    let mut host = PertUiHost::new(FontSource::none());
    theme::write(host.runtime()).unwrap();
    host.sync_viewport(800, 600, 1.0).unwrap();
    let (mut rate, overlay) = overlay(host.runtime_mut()).unwrap();
    let root = host.mount_tree(overlay).unwrap();
    host.tick_at(Duration::ZERO).unwrap();
    let frame = Duration::from_millis(5);
    // Allow the polled series to deliver the reading on a later frame.
    for index in 1..=110 {
        rate.count(frame).unwrap();
        host.tick_at(frame * index).unwrap();
    }
    let gauge = host
        .runtime()
        .find_descendant(&root, "gauge")
        .unwrap()
        .unwrap();
    let driver = pert_ui::testing::Driver::new(host.runtime_mut());
    assert_eq!(
        driver.semantics(&gauge).unwrap().value,
        Some(pert_ui::SemanticValue::Text(
            "200 fps  5.0 ms (current)".into()
        ))
    );
}

#[test]
fn a_reading_is_the_mean_of_half_a_second() {
    let mut count = Count::default();
    let times = [10, 30].map(Duration::from_millis);
    let readings: Vec<_> = (0..40)
        .filter_map(|frame| count.add(times[frame % 2]))
        .collect();
    assert_eq!(readings.len(), 1);
    assert!(readings[0].abs_diff(Duration::from_millis(20)) < Duration::from_millis(1));
    // One slow frame is enough for a reading.
    assert!(count.add(Duration::from_secs(2)).is_some());
}
