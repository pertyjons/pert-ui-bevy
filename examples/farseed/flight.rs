//! Flying: the ship, its autopilot, the jump, and what of them is in the scene.
//!
//! Lengths are in radii of the planet, which is in the middle.

use super::{
    cockpit::{Contact, ContactId, Order, Phase, Sight},
    console::{Console, Page},
    scene::{Displayed, OnlyIn, Orbits, SceneAssets, moon_place, visible_in},
    survey::{Moon, Seed, Survey},
    theme::Era,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{NoFrustumCulling, RenderLayers},
    mesh::PrimitiveTopology,
    prelude::*,
};
use pert_ui::RuntimeError;
use pert_ui_bevy::PertUiHost;
use std::f32::consts::TAU;

/// What the camera sees instead of the system during a jump.
const LAYER: usize = 3;
/// Highest speed, in radii a second.
const TOP_SPEED: f32 = 0.9;
/// Distance from the planet at which the ship turns no further away.
const FARTHEST: f32 = 18.0;
/// Closest to the middle of the planet.
const NEAREST: f32 = 1.2;
/// Height below which the hull gets hot.
const AIR: f32 = 0.7;
/// Seconds until the drive is ready again.
const RECHARGE: f32 = 9.0;
const SPOOL: f32 = 1.4;
const TUNNEL: f32 = 2.8;
/// How far into the tunnel the other system is reached.
const HALFWAY: f32 = 1.2;
/// The streaks repeat after this distance.
const STREAKS: f32 = 60.0;
const STATION_RADIUS: f32 = 0.09;

/// Something in the system, at its place in the scene.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Body {
    pub(crate) id: ContactId,
    pub(crate) place: Vec3,
    pub(crate) radius: f32,
}

impl Body {
    /// How near the ship can come to its middle.
    fn nearest(&self) -> f32 {
        match self.id {
            ContactId::Planet => NEAREST,
            ContactId::Station | ContactId::Moon(_) => self.radius + 0.12,
        }
    }

    /// Where the autopilot stops.
    pub(crate) fn stop(&self) -> f32 {
        match self.id {
            ContactId::Planet => 2.4,
            ContactId::Station | ContactId::Moon(_) => self.radius * 2.0 + 0.4,
        }
    }
}

/// Everything in the system `seconds` after the start.
pub(crate) fn bodies(survey: &Survey, seconds: f32) -> Vec<Body> {
    let mut bodies = vec![
        Body {
            id: ContactId::Planet,
            place: Vec3::ZERO,
            radius: 1.0,
        },
        Body {
            id: ContactId::Station,
            place: moon_place(&station(survey.seed), seconds),
            radius: STATION_RADIUS,
        },
    ];
    for (number, moon) in (1..).zip(&survey.moons) {
        bodies.push(Body {
            id: ContactId::Moon(number),
            place: moon_place(moon, seconds),
            radius: moon.radius,
        });
    }
    bodies
}

/// The orbit of the station, outside a ring.
fn station(seed: Seed) -> Moon {
    Moon {
        radius: STATION_RADIUS,
        distance: 2.5,
        phase: (seed.get() % 628) as f32 / 100.0,
        tilt: 0.45,
    }
}

/// What the pilot or the autopilot does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Controls {
    /// To the right and upward, from -1 through 1.
    pub(crate) stick: Vec2,
    /// From 0 through 1.
    pub(crate) throttle: f32,
}

#[derive(Debug, Resource)]
pub(crate) struct Ship {
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
    pub(crate) speed: f32,
    /// The turn as the ship makes it, which follows the stick.
    turn: Vec2,
    /// From 0 when cool through 1.
    pub(crate) heat: f32,
    /// Of the drive, from 0 through 1.
    pub(crate) charge: f32,
    pub(crate) phase: Phase,
    /// The system it is in.
    system: Option<Seed>,
    /// Whether the page is open and has had the focus.
    open: bool,
}

impl Default for Ship {
    fn default() -> Self {
        let mut ship = Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            speed: 0.0,
            turn: Vec2::ZERO,
            heat: 0.0,
            charge: 1.0,
            phase: Phase::Cruise,
            system: None,
            open: false,
        };
        ship.arrive();
        ship
    }
}

impl Ship {
    /// Puts it at the edge of a system, on the way in.
    fn arrive(&mut self) {
        let inward =
            Transform::from_xyz(-1.2, 1.7, 6.4).looking_at(Vec3::new(0.5, 0.3, 0.0), Vec3::Y);
        self.position = inward.translation;
        self.rotation = inward.rotation;
        self.turn = Vec2::ZERO;
        self.heat = 0.0;
    }

    /// Where the pilot looks from. The ship leans into its turns.
    pub(crate) fn eye(&self) -> Transform {
        let lean = Quat::from_rotation_z(-self.turn.x * 0.35);
        Transform::from_translation(self.position).with_rotation(self.rotation * lean)
    }

    pub(crate) fn altitude(&self) -> f32 {
        self.position.length() - 1.0
    }

    pub(crate) fn fly(&mut self, controls: Controls, bodies: &[Body], seconds: f32) {
        // A long frame must not carry it through anything.
        let seconds = seconds.min(0.1);
        let toward =
            |from: f32, to: f32, pace: f32| from + (to - from) * (1.0 - (-pace * seconds).exp());
        let stick = controls.stick.clamp(Vec2::NEG_ONE, Vec2::ONE);
        self.turn = Vec2::new(
            toward(self.turn.x, stick.x, 5.0),
            toward(self.turn.y, stick.y, 5.0),
        );
        let turned = self.rotation
            * Quat::from_rotation_y(-self.turn.x * 0.9 * seconds)
            * Quat::from_rotation_x(self.turn.y * 0.8 * seconds);
        // Comes back level by itself.
        let slope = (turned * Vec3::X).y;
        self.rotation = (turned * Quat::from_rotation_z(-slope * 1.2 * seconds)).normalize();

        self.speed = toward(
            self.speed,
            controls.throttle.clamp(0.0, 1.0) * TOP_SPEED,
            1.6,
        );
        self.position += self.rotation * Vec3::NEG_Z * self.speed * seconds;
        for body in bodies {
            let away = self.position - body.place;
            if away.length() < body.nearest() {
                let out = away.try_normalize().unwrap_or(Vec3::Y);
                self.position = body.place + out * body.nearest();
            }
        }
        self.position = self.position.clamp_length_max(FARTHEST);

        let depth = (1.0 - self.altitude() / AIR).max(0.0);
        let heat = (depth * (0.35 + 1.2 * self.speed / TOP_SPEED)).min(1.0);
        self.heat = toward(self.heat, heat, 0.8);
    }

    /// Counts the jump on. `true` once, when the other system is reached.
    pub(crate) fn jump_on(&mut self, seconds: f32) -> bool {
        match self.phase {
            Phase::Cruise => {
                self.charge = (self.charge + seconds / RECHARGE).min(1.0);
                false
            }
            Phase::Spool(share) => {
                let share = share + seconds / SPOOL;
                self.phase = if share < 1.0 {
                    Phase::Spool(share)
                } else {
                    self.charge = 0.0;
                    Phase::Tunnel(0.0)
                };
                false
            }
            Phase::Tunnel(before) => {
                let share = before + seconds / TUNNEL;
                self.phase = if share < 1.0 {
                    Phase::Tunnel(share)
                } else {
                    Phase::Cruise
                };
                let halfway = HALFWAY / TUNNEL;
                before < halfway && share >= halfway
            }
        }
    }

    /// Whether a jump can begin.
    pub(crate) fn ready(&self) -> bool {
        self.phase == Phase::Cruise && self.charge >= 1.0
    }

    /// Steers toward `target` and stops before it, around the planet if that is
    /// in the way.
    pub(crate) fn autopilot(&self, target: &Body) -> Controls {
        let way = target.place - self.position;
        let mut goal = target.place;
        let mut left = way.length() - target.stop();
        if target.id != ContactId::Planet {
            let share = -self.position.dot(way) / way.length_squared().max(1e-6);
            let closest = self.position + way * share;
            if (0.0..1.0).contains(&share) && closest.length() < 1.45 {
                let beside = closest
                    .try_normalize()
                    .unwrap_or_else(|| way.any_orthonormal_vector());
                goal = beside * 1.9;
                // Not where to stop.
                left = 1.0;
            }
        }
        let ahead = self.rotation.inverse() * (goal - self.position);
        let aside = Vec2::new(ahead.x.atan2(-ahead.z), ahead.y.atan2(ahead.xz().length()));
        let throttle = if aside.length() > 0.7 {
            0.08
        } else {
            (left * 1.1).clamp(0.0, 1.0)
        };
        Controls {
            stick: (aside * 2.5).clamp(Vec2::NEG_ONE, Vec2::ONE),
            throttle,
        }
    }

    /// What is seen from the ship.
    pub(crate) fn sight(&self, survey: &Survey, bodies: &[Body]) -> Sight {
        let eye = self.eye();
        let back = eye.rotation.inverse();
        let contacts = bodies.iter().map(|body| Contact {
            id: body.id,
            name: body.id.name(survey),
            place: back * (body.place - self.position),
            radius: body.radius,
            hidden: body.id != ContactId::Planet && behind_planet(self.position, body.place),
        });
        Sight {
            contacts: contacts.collect(),
            altitude: self.altitude(),
            heat: self.heat,
            phase: self.phase,
        }
    }
}

/// Whether the planet hides `place` from `eye`.
fn behind_planet(eye: Vec3, place: Vec3) -> bool {
    let way = place - eye;
    let share = -eye.dot(way) / way.length_squared().max(1e-6);
    (0.0..1.0).contains(&share) && (eye + way * share).length() < 1.0
}

/// The station, which only the flight page shows.
#[derive(Component)]
pub(crate) struct Station;

/// The stars as they rush by during a jump.
#[derive(Component)]
pub(crate) struct Streaks;

pub(crate) fn build(
    mut commands: Commands,
    assets: Res<SceneAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    commands.spawn((
        Mesh3d(meshes.add(streaks())),
        MeshMaterial3d(assets.lines()),
        NoFrustumCulling,
        RenderLayers::layer(LAYER),
        Streaks,
    ));
    commands.spawn((
        Transform::default(),
        Visibility::Hidden,
        Station,
        children![
            (
                Mesh3d(meshes.add(Torus {
                    minor_radius: 0.13,
                    major_radius: 0.85,
                })),
                MeshMaterial3d(assets.moon_ground()),
                NoFrustumCulling,
                OnlyIn(Era::Survey),
            ),
            (
                Mesh3d(meshes.add(Cylinder::new(0.24, 1.1))),
                MeshMaterial3d(assets.moon_ground()),
                NoFrustumCulling,
                OnlyIn(Era::Survey),
            ),
            (
                Mesh3d(meshes.add(Cuboid::new(1.7, 0.09, 0.09))),
                MeshMaterial3d(assets.moon_ground()),
                NoFrustumCulling,
                OnlyIn(Era::Survey),
            ),
            (
                Mesh3d(meshes.add(station_lines())),
                MeshMaterial3d(assets.lines()),
                NoFrustumCulling,
                OnlyIn(Era::Retro),
                visible_in(Era::Retro, Era::Survey),
            )
        ],
    ));
}

/// Does what the pilot wants, and shows the instruments where that led.
pub(crate) fn fly(
    console: NonSend<Console>,
    mut host: NonSendMut<PertUiHost>,
    displayed: Res<Displayed>,
    time: Res<Time>,
    mut ship: ResMut<Ship>,
) -> Result {
    let cockpit = &console.cockpit;
    let survey = &displayed.0;
    if ship.system.replace(survey.seed) != Some(survey.seed) {
        ship.arrive();
        cockpit.target.set(ContactId::Station)?;
    }
    if !take_seat(&console, &mut host, &mut ship)? {
        return Ok(());
    }

    let bodies = bodies(survey, time.elapsed_secs_wrapped());
    pilot(&console, &mut ship, survey, &bodies, time.delta_secs())
}

/// Whether the page is open. Gives it the keys once it can take them.
pub(crate) fn take_seat(
    console: &Console,
    host: &mut PertUiHost,
    ship: &mut Ship,
) -> Result<bool, RuntimeError> {
    if console.page.get()? != Page::Flight {
        console.cockpit.helm.release();
        ship.open = false;
        return Ok(false);
    }
    // The page is still hidden in the frame that opens it.
    if !ship.open && host.runtime().can_focus(&console.cockpit_view)? {
        host.runtime_mut().focus(&console.cockpit_view)?;
        ship.open = true;
    }
    Ok(true)
}

/// A frame of `seconds` at the helm.
pub(crate) fn pilot(
    console: &Console,
    ship: &mut Ship,
    survey: &Survey,
    bodies: &[Body],
    seconds: f32,
) -> Result {
    let cockpit = &console.cockpit;
    for order in cockpit.helm.orders() {
        match order {
            Order::Aim(id) => cockpit.target.set(id)?,
            Order::NextTarget => {
                let now = cockpit.target.get()?;
                let at = bodies.iter().position(|body| body.id == now);
                let next = at.map_or(0, |at| (at + 1) % bodies.len());
                if let Some(body) = bodies.get(next) {
                    cockpit.target.set(body.id)?;
                }
            }
            Order::Autopilot => cockpit.autopilot.set(!cockpit.autopilot.get()?)?,
            Order::Jump if ship.ready() => ship.phase = Phase::Spool(0.0),
            Order::Jump => {}
        }
    }

    let stick = cockpit.helm.stick();
    if stick != Vec2::ZERO && cockpit.autopilot.get()? {
        cockpit.autopilot.set(false)?;
    }
    let target = cockpit.target.get()?;
    let target = bodies.iter().find(|body| body.id == target);
    let controls = match target {
        Some(target) if cockpit.autopilot.get()? => {
            let controls = ship.autopilot(target);
            cockpit.set_throttle(controls.throttle)?;
            controls
        }
        _ => {
            let nudge = cockpit.helm.nudge();
            if nudge != 0.0 {
                cockpit.set_throttle(cockpit.throttle()? + nudge)?;
            }
            Controls {
                stick,
                throttle: cockpit.throttle()?,
            }
        }
    };
    if !matches!(ship.phase, Phase::Tunnel(_)) {
        ship.fly(controls, bodies, seconds);
    }
    if ship.jump_on(seconds) {
        console.seed.set(cockpit.destination.get()?.into())?;
    }
    cockpit.show(ship, survey, bodies)?;
    Ok(())
}

/// Shows the station on this page, and where it is.
pub(crate) fn moor(
    console: NonSend<Console>,
    displayed: Res<Displayed>,
    time: Res<Time>,
    parts: Single<(&mut Transform, &mut Visibility), With<Station>>,
) -> Result {
    let (mut transform, mut visibility) = parts.into_inner();
    visibility.set_if_neq(if console.page.get()? == Page::Flight {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let seconds = time.elapsed_secs_wrapped();
    *transform = Transform::from_translation(moon_place(&station(displayed.0.seed), seconds))
        .with_rotation(Quat::from_rotation_x(1.1) * Quat::from_rotation_y(seconds * 0.4))
        .with_scale(Vec3::splat(STATION_RADIUS));
    Ok(())
}

/// Shows the camera streaks instead of the system during a jump.
pub(crate) fn rush(
    mut commands: Commands,
    console: NonSend<Console>,
    ship: Res<Ship>,
    camera: Single<(Entity, Option<&RenderLayers>), With<Orbits>>,
    mut streaks: Single<&mut Transform, With<Streaks>>,
) -> Result {
    let layers = match ship.phase {
        Phase::Tunnel(share) if console.page.get()? == Page::Flight => {
            let run = (share * 9.0 * STREAKS) % STREAKS;
            **streaks = ship.eye() * Transform::from_xyz(0.0, 0.0, run);
            RenderLayers::layer(LAYER)
        }
        _ => RenderLayers::default(),
    };
    let (camera, before) = *camera;
    if before.cloned().unwrap_or_default() != layers {
        commands.entity(camera).insert(layers);
    }
    Ok(())
}

fn lines(points: Vec<[f32; 3]>, colors: Vec<[f32; 4]>) -> Mesh {
    Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

/// Lines along the way, the second half like the first.
fn streaks() -> Mesh {
    const LINES: u16 = 700;
    let (mut points, mut colors) = (Vec::new(), Vec::new());
    for line in 0..LINES {
        // Spreads evenly without dice.
        let share = |step: f32| (f32::from(line) * step).fract();
        let (sin, cos) = (share(0.618_034) * TAU).sin_cos();
        let radius = 0.7 + 7.0 * share(0.414_214);
        let start = -STREAKS * share(0.732_051);
        let light = 0.25 + 0.75 * share(0.236_068);
        for z in [start, start - STREAKS] {
            for (z, light) in [(z, light), (z - 2.0 - 5.0 * share(0.302_776), 0.0)] {
                points.push([cos * radius, sin * radius, z]);
                colors.push([light, light, light, 1.0]);
            }
        }
    }
    lines(points, colors)
}

/// Two circles, their connections and the hub.
fn station_lines() -> Mesh {
    const TURNS: u16 = 24;
    let mut points = Vec::new();
    let at = |turn: u16, radius: f32, y: f32| {
        let (sin, cos) = (f32::from(turn) / f32::from(TURNS) * TAU).sin_cos();
        [cos * radius, y, sin * radius]
    };
    for turn in 0..TURNS {
        for (radius, y) in [(1.0, 0.0), (0.72, 0.0), (0.24, 0.55), (0.24, -0.55)] {
            points.extend([at(turn, radius, y), at(turn + 1, radius, y)]);
        }
        if turn % 6 == 0 {
            points.extend([at(turn, 0.24, 0.0), at(turn, 1.0, 0.0)]);
            points.extend([at(turn, 0.24, 0.55), at(turn, 0.24, -0.55)]);
        }
    }
    let colors = vec![[1.0; 4]; points.len()];
    lines(points, colors)
}
