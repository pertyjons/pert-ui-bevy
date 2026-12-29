//! The 3D scene: the planet, its surroundings and the camera around it.

use super::{
    console::{Console, Page},
    deck,
    flight::Ship,
    instruments::Orbit,
    survey::{Dice, Moon, Seed, Stream, Survey, WorldSettings},
    terrain::{Globe, Terrain},
    theme::Era,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::{SubCameraView, visibility::NoFrustumCulling},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use pert_ui::WidgetId;
use pert_ui_bevy::PertUiHost;
use std::f32::consts::TAU;

/// Direction from the planet to its sun.
const SUN: Vec3 = Vec3::new(0.72, 0.34, 0.6);
/// Inner and outer edge of a ring, in planet radii.
const RING: (f32, f32) = (1.35, 2.1);
/// Width of the atmosphere's image, in planet radii.
const HAZE_SIZE: f32 = 3.0;

/// The system on display.
#[derive(Resource)]
pub(crate) struct Displayed(pub(crate) Survey);

/// Spheres the world's meshes are shaped from.
#[derive(Resource)]
pub(crate) struct Globes {
    surface: Globe,
    clouds: Globe,
    wire: Globe,
}

impl Globes {
    pub(crate) fn new() -> Result<Self> {
        Ok(Self {
            surface: Globe::new(64)?,
            clouds: Globe::new(40)?,
            wire: Globe::new(11)?,
        })
    }
}

/// Assets that are replaced when the world or the look changes.
#[derive(Resource)]
pub(crate) struct SceneAssets {
    surface: Handle<Mesh>,
    clouds: Handle<Mesh>,
    cloud_strokes: Handle<Mesh>,
    wire: Handle<Mesh>,
    stars: Handle<Mesh>,
    ground: Handle<StandardMaterial>,
    haze: Handle<StandardMaterial>,
    moon: Handle<Mesh>,
    moon_wire: Handle<Mesh>,
    lines: Handle<StandardMaterial>,
    moon_ground: Handle<StandardMaterial>,
    ring: Handle<Mesh>,
    ring_wire: Handle<Mesh>,
    ring_ice: Handle<StandardMaterial>,
}

impl SceneAssets {
    /// The stars all around, 300 away.
    pub(crate) fn stars(&self) -> Handle<Mesh> {
        self.stars.clone()
    }

    /// What moons and other bodies without colors of their own are made of.
    pub(crate) fn moon_ground(&self) -> Handle<StandardMaterial> {
        self.moon_ground.clone()
    }

    /// What lines and stars are drawn with.
    pub(crate) fn lines(&self) -> Handle<StandardMaterial> {
        self.lines.clone()
    }
}

/// The camera around the planet.
#[derive(Component)]
pub(crate) struct Orbits;

/// Something drawn in only one of the looks.
#[derive(Clone, Copy, Component, Eq, PartialEq)]
pub(crate) struct OnlyIn(pub(crate) Era);

/// Turns with the planet.
#[derive(Component)]
pub(crate) struct Spins;

/// The glow around the planet, which always faces the camera.
#[derive(Component)]
pub(crate) struct Haze;

/// Belongs to the displayed system and is replaced with it.
#[derive(Component)]
pub(crate) struct Companion;

#[derive(Component)]
pub(crate) struct Orbiting(Moon);

pub(crate) fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) -> Result {
    let unlit = |color: Color| StandardMaterial {
        base_color: color,
        unlit: true,
        ..default()
    };
    let blended = StandardMaterial {
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    };
    let empty = || {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
    };
    let assets = SceneAssets {
        surface: meshes.add(empty()),
        clouds: meshes.add(empty()),
        cloud_strokes: meshes.add(empty()),
        wire: meshes.add(empty()),
        stars: meshes.add(empty()),
        ground: materials.add(StandardMaterial::default()),
        haze: materials.add(StandardMaterial {
            base_color_texture: Some(images.add(haze_image())),
            alpha_mode: AlphaMode::Blend,
            ..unlit(Color::WHITE)
        }),
        moon: meshes.add(Sphere::new(1.0).mesh().ico(12)?),
        moon_wire: meshes.add(Globe::new(2)?.wire_mesh(|_| 1.02)),
        lines: materials.add(unlit(Color::WHITE)),
        moon_ground: materials.add(StandardMaterial::default()),
        ring: meshes.add(ring_mesh()),
        ring_wire: meshes.add(ring_wire_mesh()),
        ring_ice: materials.add(StandardMaterial {
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..blended.clone()
        }),
    };

    commands.spawn((
        Camera3d::default(),
        Orbits,
        Projection::from(PerspectiveProjection {
            fov: deck::FIELD_OF_VIEW,
            ..default()
        }),
        // A little light on the night side.
        AmbientLight {
            color: Color::srgb(0.55, 0.68, 1.0),
            brightness: 45.0,
            ..default()
        },
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 6_500.0,
            color: Color::srgb(1.0, 0.96, 0.9),
            ..default()
        },
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Mesh3d(assets.surface.clone()),
        MeshMaterial3d(assets.ground.clone()),
        Spins,
    ));
    commands.spawn((
        Mesh3d(assets.clouds.clone()),
        MeshMaterial3d(materials.add(blended)),
        NotShadowCaster,
        Spins,
        OnlyIn(Era::Survey),
    ));
    commands.spawn((
        Mesh3d(assets.cloud_strokes.clone()),
        MeshMaterial3d(assets.lines.clone()),
        Spins,
        OnlyIn(Era::Retro),
    ));
    commands.spawn((
        Mesh3d(assets.wire.clone()),
        MeshMaterial3d(assets.lines.clone()),
        Spins,
        OnlyIn(Era::Retro),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::from_length(HAZE_SIZE))),
        MeshMaterial3d(assets.haze.clone()),
        Haze,
        OnlyIn(Era::Survey),
    ));
    commands.spawn((
        Mesh3d(assets.stars.clone()),
        MeshMaterial3d(assets.lines.clone()),
        NoFrustumCulling,
    ));
    commands.insert_resource(assets);
    Ok(())
}

/// Tells the user when travelling or trading led to a new rank.
pub(crate) fn announce(console: NonSend<Console>) -> Result {
    Ok(console.announce()?)
}

/// Shows the system the user has chosen, once it is another one.
pub(crate) fn travel(
    mut commands: Commands,
    console: NonSend<Console>,
    mut displayed: ResMut<Displayed>,
    companions: Query<Entity, With<Companion>>,
    assets: Res<SceneAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut populated: Local<bool>,
) -> Result {
    let seed = Seed::try_from(console.seed.get()?)?;
    let moved = seed != displayed.0.seed;
    if !moved && *populated {
        return Ok(());
    }
    *populated = true;
    let era = console.era.get()?;
    if moved {
        displayed.0 = Survey::new(seed);
        console.show(&displayed.0)?;
        console.trader.update(|trader| trader.arrive(seed))?;
    }
    meshes.insert(&assets.stars, star_mesh(seed))?;
    for entity in &companions {
        commands.entity(entity).despawn();
    }
    for moon in &displayed.0.moons {
        commands.spawn((
            Mesh3d(assets.moon.clone()),
            MeshMaterial3d(assets.moon_ground.clone()),
            Transform::from_scale(Vec3::splat(moon.radius)),
            // Culling does not know about the part of the view behind panels.
            NoFrustumCulling,
            Orbiting(*moon),
            Companion,
            children![(
                Mesh3d(assets.moon_wire.clone()),
                MeshMaterial3d(assets.lines.clone()),
                NoFrustumCulling,
                OnlyIn(Era::Retro),
                visible_in(Era::Retro, era),
            )],
        ));
    }
    if displayed.0.ringed {
        for (part, mesh, material) in [
            (Era::Survey, &assets.ring, &assets.ring_ice),
            (Era::Retro, &assets.ring_wire, &assets.lines),
        ] {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_rotation(Quat::from_rotation_z(0.32)),
                NoFrustumCulling,
                NotShadowCaster,
                OnlyIn(part),
                visible_in(part, era),
                Companion,
            ));
        }
    }
    Ok(())
}

/// Rebuilds the meshes the turned dials affect.
pub(crate) fn shape(
    console: NonSend<Console>,
    displayed: Res<Displayed>,
    globes: Res<Globes>,
    assets: Res<SceneAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut built: Local<Option<(Seed, WorldSettings)>>,
) -> Result {
    let survey = &displayed.0;
    let settings = console.settings()?;
    let before = built.replace((survey.seed, settings));
    if before == Some((survey.seed, settings)) {
        return Ok(());
    }
    let old = before
        .filter(|(seed, _)| *seed == survey.seed)
        .map(|(_, settings)| settings);
    let terrain = Terrain::new(survey, settings);
    // Neither the clouds nor the air change the ground.
    let same_ground = old.is_some_and(|old| {
        WorldSettings {
            clouds: settings.clouds,
            air: settings.air,
            ..old
        } == settings
    });
    if !same_ground {
        meshes.insert(&assets.surface, terrain.surface_mesh(&globes.surface))?;
        meshes.insert(
            &assets.wire,
            globes
                .wire
                .wire_mesh(|direction| terrain.radius(direction) + 0.012),
        )?;
        console.measure(survey, &terrain, terrain.land_share(&globes.wire))?;
    }
    if old.is_none_or(|old| old.clouds != settings.clouds) {
        meshes.insert(&assets.clouds, terrain.cloud_mesh(&globes.clouds))?;
        meshes.insert(&assets.cloud_strokes, terrain.cloud_strokes(&globes.clouds))?;
    }
    if let Some(mut haze) = materials.get_mut(&assets.haze) {
        let [r, g, b] = survey.climate.bands().air;
        haze.base_color = Color::srgb_u8(r, g, b).with_alpha(settings.air);
    }
    Ok(())
}

pub(crate) fn visible_in(part: Era, era: Era) -> Visibility {
    if part == era {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Switches the scene between solid ground and lines.
pub(crate) fn change_era(
    console: NonSend<Console>,
    assets: Res<SceneAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut parts: Query<(&OnlyIn, &mut Visibility)>,
    mut clear: ResMut<ClearColor>,
    mut shown: Local<Option<Era>>,
) -> Result {
    let era = console.era.get()?;
    if shown.replace(era) == Some(era) {
        return Ok(());
    }
    let retro = era == Era::Retro;
    for (part, mut visibility) in &mut parts {
        visibility.set_if_neq(visible_in(part.0, era));
    }
    clear.0 = if retro {
        Color::BLACK
    } else {
        Color::srgb_u8(3, 6, 13)
    };
    // The black ground hides the lines behind it.
    if let Some(mut ground) = materials.get_mut(&assets.ground) {
        ground.unlit = retro;
        ground.base_color = if retro { Color::BLACK } else { Color::WHITE };
        ground.perceptual_roughness = 0.82;
        ground.reflectance = 0.3;
    }
    if let Some(mut moon) = materials.get_mut(&assets.moon_ground) {
        moon.unlit = retro;
        moon.base_color = if retro {
            Color::BLACK
        } else {
            Color::srgb(0.46, 0.44, 0.42)
        };
        moon.perceptual_roughness = 0.95;
    }
    Ok(())
}

/// Where a moon is `seconds` after the start.
pub(crate) fn moon_place(moon: &Moon, seconds: f32) -> Vec3 {
    let angle = moon.phase + seconds * 0.5 / moon.distance.powf(1.5);
    Quat::from_rotation_x(moon.tilt) * Quat::from_rotation_y(angle) * Vec3::X * moon.distance
}

pub(crate) fn turn(
    time: Res<Time>,
    displayed: Res<Displayed>,
    mut spinning: Query<&mut Transform, (With<Spins>, Without<Orbiting>)>,
    mut moons: Query<(&Orbiting, &mut Transform), Without<Spins>>,
) {
    let seconds = time.elapsed_secs_wrapped();
    // An hour on the planet passes in a second or two.
    let angle = (seconds * 1.4 / displayed.0.day_hours * TAU) % TAU;
    for mut transform in &mut spinning {
        transform.rotation = Quat::from_rotation_y(angle);
    }
    for (Orbiting(moon), mut transform) in &mut moons {
        transform.translation = moon_place(moon, seconds);
    }
}

type PlanetCamera = (With<Orbits>, Without<Haze>);

/// Moves the camera, and centers its picture in the view the panels leave.
pub(crate) fn look(
    console: NonSend<Console>,
    host: NonSend<PertUiHost>,
    ship: Res<Ship>,
    window: Single<&Window>,
    camera: Single<(&mut Camera, &mut Transform), PlanetCamera>,
    mut haze: Single<&mut Transform, With<Haze>>,
) -> Result {
    let Orbit {
        yaw,
        pitch,
        distance,
    } = console.orbit.get()?;
    let (mut camera, mut transform) = camera.into_inner();
    let page = console.page.get()?;
    let (rotation, distance) = if page == Page::Flight {
        *transform = ship.eye();
        // Toward the planet, which need not be ahead.
        let facing = Transform::default().looking_to(-ship.position, Vec3::Y);
        (facing.rotation, ship.position.length())
    } else {
        let rotation = Quat::from_euler(EulerRot::YXZ, yaw, -pitch, 0.0);
        *transform =
            Transform::from_translation(rotation * Vec3::Z * distance).with_rotation(rotation);
        (rotation, distance)
    };

    // A sphere's outline is wider than the sphere, the more so the closer it is.
    let outline = 1.0 / (1.0 - distance.powi(-2)).sqrt();
    let toward_sun = rotation.inverse() * SUN;
    **haze = Transform::from_rotation(
        rotation * Quat::from_rotation_z(toward_sun.y.atan2(toward_sun.x)),
    )
    .with_scale(Vec3::splat(outline));

    let view = match page {
        // Leaves the lower part to the deck, over which the planet reaches a bit.
        Page::Bridge => picture(&host, &window, &console.windscreen, 0.72)?,
        Page::Flight => picture(&host, &window, &console.cockpit_view, 1.0)?,
        _ => picture(&host, &window, &console.view, 1.0)?,
    };
    if camera.sub_camera_view != view {
        camera.sub_camera_view = view;
    }
    Ok(())
}

/// The view of a camera whose picture belongs in a component, in the upper
/// `share` of its height.
pub(crate) fn picture(
    host: &PertUiHost,
    window: &Window,
    component: &WidgetId,
    share: f32,
) -> Result<Option<SubCameraView>> {
    let ui = host.runtime();
    let scale = ui.viewport().scale() as f32;
    Ok(ui.bounds(component)?.and_then(|bounds| {
        let place = [
            bounds.x(),
            bounds.y(),
            bounds.width(),
            bounds.height() * share,
        ];
        sub_view(place.map(|side| side * scale), window.physical_size())
    }))
}

/// Extends the picture of the area `[x, y, width, height]` to the whole window.
pub(crate) fn sub_view([x, y, width, height]: [f32; 4], window: UVec2) -> Option<SubCameraView> {
    let full_size = Vec2::new(width, height).round().as_uvec2();
    (full_size.min_element() > 0 && window.min_element() > 0).then_some(SubCameraView {
        full_size,
        offset: -Vec2::new(x, y),
        size: window,
    })
}

/// A glow that begins at the planet's outline, brightest toward `+X`.
fn haze_image() -> Image {
    const SIZE: u32 = 256;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) / SIZE as f32 - 0.5;
            let at = at * HAZE_SIZE;
            let height = (at.length() - 1.0).max(0.0);
            // Reaches zero before the image ends.
            let fade = (-height * 11.0).exp() * (1.0 - height / 0.5).clamp(0.0, 1.0);
            let day = ((at.normalize_or_zero().x + 0.75) / 1.5).clamp(0.0, 1.0);
            let alpha = fade * (0.05 + 0.95 * day * day);
            pixels.extend([255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn star_mesh(seed: Seed) -> Mesh {
    let mut dice = Dice::new(seed, Stream::Stars);
    let (mut positions, mut colors) = (Vec::new(), Vec::new());
    for _ in 0..1_600 {
        let y = dice.between(-1.0, 1.0);
        let angle = dice.between(0.0, TAU);
        let ring = (1.0 - y * y).sqrt();
        positions.push([
            ring * angle.cos() * 300.0,
            y * 300.0,
            ring * angle.sin() * 300.0,
        ]);
        // Few are bright; some are warm and some are cold.
        let light = 0.06 + dice.between(0.0, 1.0).powi(5) * 0.94;
        let warm = dice.between(0.75, 1.0);
        let cold = dice.between(0.75, 1.0);
        colors.push([light * warm, light * warm.min(cold), light * cold, 1.0]);
    }
    Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// The ring as a few circles.
fn ring_wire_mesh() -> Mesh {
    const TURNS: u32 = 96;
    let positions: Vec<_> = [0.0, 0.3, 0.38, 0.75, 1.0]
        .into_iter()
        .flat_map(|across| {
            let radius = RING.0 + (RING.1 - RING.0) * across;
            (0..TURNS).flat_map(move |turn| {
                [turn, turn + 1].map(|turn| {
                    let (sin, cos) = (turn as f32 / TURNS as f32 * TAU).sin_cos();
                    [radius * cos, 0.0, radius * sin]
                })
            })
        })
        .collect();
    Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
}

/// Bands of ice around the equator.
pub(crate) fn ring_mesh() -> Mesh {
    const TURNS: u32 = 128;
    const BANDS: u32 = 24;
    let (mut positions, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for turn in 0..=TURNS {
        let (sin, cos) = (turn as f32 / TURNS as f32 * TAU).sin_cos();
        for band in 0..=BANDS {
            let across = band as f32 / BANDS as f32;
            let radius = RING.0 + (RING.1 - RING.0) * across;
            positions.push([radius * cos, 0.0, radius * sin]);
            let ripple = (across * 41.0).sin() * (across * 17.0).cos();
            let edge = (across * (1.0 - across) * 8.0).min(1.0);
            colors.push([0.72, 0.66, 0.56, edge * (0.34 + 0.26 * ripple)]);
            if turn < TURNS && band < BANDS {
                let here = turn * (BANDS + 1) + band;
                let ahead = here + BANDS + 1;
                indices.extend([here, ahead, here + 1, here + 1, ahead, ahead + 1]);
            }
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
