//! The planet, as a thing of the application on a component of the interface.

use crate::farseed::{
    console::Console,
    scene::{moon_place, ring_mesh},
    survey::{Seed, Survey, WorldSettings},
    terrain::{Globe, Terrain},
};
use bevy::{light::NotShadowCaster, prelude::*};
use pert_ui_bevy_3d::SolidUi;
use std::f32::consts::TAU;

/// Radius of the planet as a share of the view, from the nearest distance to it
/// that shows all of the ring.
const SHARE: f32 = 0.78;

/// What turns with the ground.
#[derive(Component)]
pub(crate) struct Spins;

/// The planet that is shown, with its sky, ring and moons.
pub(crate) struct Shown {
    planet: Entity,
    on: Entity,
    seed: Seed,
    settings: WorldSettings,
    survey: Survey,
}

/// Puts the planet on its view when that or the planet is new. It goes away with
/// the view, which another page does not have.
pub(crate) fn place(
    mut commands: Commands,
    ui: NonSend<SolidUi>,
    console: NonSend<Console>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut globe: Local<Option<Globe>>,
    mut shown: ResMut<PlanetShown>,
) -> Result {
    let Some(view) = ui.entity(&console.view) else {
        shown.0 = None;
        return Ok(());
    };
    let seed = Seed::try_from(console.seed.get()?)?;
    let settings = console.settings()?;
    let same = |shown: &Shown| (shown.on, shown.seed, shown.settings) == (view, seed, settings);
    if shown.0.as_ref().is_some_and(same) {
        return Ok(());
    }
    if let Some(old) = &shown.0 {
        commands.entity(old.planet).try_despawn();
    }
    let globe = match &mut *globe {
        Some(globe) => globe,
        none => none.insert(Globe::new(48)?),
    };
    let survey = Survey::new(seed);
    let terrain = Terrain::new(&survey, settings);
    let mut dull = |color: Color, alpha_mode| {
        materials.add(StandardMaterial {
            base_color: color,
            alpha_mode,
            perceptual_roughness: 0.9,
            reflectance: 0.2,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    };
    let ground = dull(Color::WHITE, AlphaMode::Opaque);
    let sky = dull(Color::WHITE, AlphaMode::Blend);
    let rock = dull(Color::srgb(0.46, 0.44, 0.42), AlphaMode::Opaque);
    let mut planet = commands.spawn((Transform::default(), Visibility::default(), ChildOf(view)));
    planet.with_children(|planet| {
        planet.spawn((
            Mesh3d(meshes.add(terrain.surface_mesh(globe))),
            MeshMaterial3d(ground),
            Spins,
        ));
        planet.spawn((
            Mesh3d(meshes.add(terrain.cloud_mesh(globe))),
            MeshMaterial3d(sky.clone()),
            NotShadowCaster,
            Spins,
        ));
        if survey.ringed {
            planet.spawn((
                Mesh3d(meshes.add(ring_mesh())),
                MeshMaterial3d(sky),
                Transform::from_rotation(Quat::from_rotation_z(0.32)),
                NotShadowCaster,
            ));
        }
        let moon = meshes.add(Sphere::new(1.0));
        for place in &survey.moons {
            planet.spawn((
                Mesh3d(moon.clone()),
                MeshMaterial3d(rock.clone()),
                Transform::from_translation(moon_place(place, 0.0))
                    .with_scale(Vec3::splat(place.radius)),
            ));
        }
    });
    shown.0 = Some(Shown {
        planet: planet.id(),
        on: view,
        seed,
        settings,
        survey,
    });
    Ok(())
}

/// What [`place`] did last.
#[derive(Default, Resource)]
pub(crate) struct PlanetShown(Option<Shown>);

/// Turns the planet as it was dragged in the view, and lets the days pass.
pub(crate) fn turn(
    ui: NonSend<SolidUi>,
    console: NonSend<Console>,
    shown: Res<PlanetShown>,
    time: Res<Time>,
    mut others: Query<&mut Transform, Without<Spins>>,
    mut spinning: Query<&mut Transform, With<Spins>>,
) -> Result {
    let Some(shown) = &shown.0 else {
        return Ok(());
    };
    let Ok(mut planet) = others.get_mut(shown.planet) else {
        return Ok(());
    };
    let Some(area) = ui.area(&console.view) else {
        return Ok(());
    };
    let orbit = console.orbit.get()?;
    let radius = area.x.min(area.y) * SHARE / orbit.distance;
    let eye = Quat::from_euler(EulerRot::YXZ, orbit.yaw, -orbit.pitch, 0.0);
    *planet = Transform {
        translation: Vec3::new(area.x / 2.0, area.y / -2.0, 0.0),
        rotation: eye.inverse(),
        scale: Vec3::splat(radius),
    };
    let day = time.elapsed_secs_wrapped() * 1.4 / shown.survey.day_hours;
    for mut part in &mut spinning {
        part.rotation = Quat::from_rotation_y(day * TAU % TAU);
    }
    Ok(())
}
