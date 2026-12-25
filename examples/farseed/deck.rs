//! The shape of the instrument deck in front of the bridge's window.
//!
//! The deck is a piece of a cylinder that bends around the viewer, tilted away at
//! the top.
//! It moves with the viewer, so a place in the picture always lies above the
//! same place on it. No scene is needed to find which.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Size of the panels on the deck, in logical pixels.
pub(crate) const SIZE: Vec2 = Vec2::new(1180.0, 300.0);
/// Vertical field of view of every camera, in radians.
pub(crate) const FIELD_OF_VIEW: f32 = 40.0 * std::f32::consts::PI / 180.0;
/// The picture must be this much wider than high to show the whole deck.
pub(crate) const WIDE: f32 = 1.72;

/// From the viewer to the middle of the deck.
const DISTANCE: f32 = 2.2;
/// Much less than the distance, so that the ends fold in toward the viewer.
const RADIUS: f32 = 1.05;
/// How far the deck reaches to each side, in radians around its axis.
const REACH: f32 = 1.15;
const HEIGHT: f32 = 2.0 * REACH * RADIUS * SIZE.y / SIZE.x;
/// How far the top leans away, in radians.
const LEAN: f32 = 0.42;
/// Width of the rim around the panels, and how deep it is.
const RIM: f32 = 0.022;
const DEPTH: f32 = 0.09;

/// Where the deck is for a viewer at the origin who looks along `-Z`, in a
/// picture `aspect` times as wide as high. It is smaller in a narrow picture.
pub(crate) fn placement(aspect: f32) -> Transform {
    let foot = Vec3::new(0.0, -HEIGHT / 2.0, -RADIUS);
    let seen_at = Vec3::new(
        0.0,
        -(FIELD_OF_VIEW / 2.0).tan() * DISTANCE * 0.96,
        -DISTANCE,
    );
    let rotation = Quat::from_rotation_x(-LEAN);
    let scale = (aspect / WIDE).clamp(0.2, 1.0);
    Transform {
        translation: seen_at - rotation * (foot * scale),
        rotation,
        scale: Vec3::splat(scale),
    }
}

/// The place on the deck, in logical pixels, below `at` in a picture of `size`.
///
/// It can lie outside the deck, on the surface continued beyond its edges, so
/// that a drag can leave the deck. `None` when nothing continues that far.
pub(crate) fn strike(at: Vec2, size: Vec2) -> Option<Vec2> {
    if size.min_element() <= 0.0 {
        return None;
    }
    let aspect = size.x / size.y;
    let half = (FIELD_OF_VIEW / 2.0).tan();
    let across = (at / size * 2.0 - 1.0) * Vec2::new(aspect * half, -half);
    let to_deck = placement(aspect).compute_affine().inverse();
    let from = to_deck.transform_point3(Vec3::ZERO);
    let toward = to_deck.transform_vector3(across.extend(-1.0));

    // The far side of the cylinder, seen from above.
    let (o, d) = (from.xz(), toward.xz());
    let (a, b, c) = (
        d.length_squared(),
        o.dot(d),
        o.length_squared() - RADIUS * RADIUS,
    );
    let root = (b * b - a * c).sqrt();
    let hit = from + toward * ((root - b) / a);
    let place = Vec2::new(
        hit.x.atan2(-hit.z) / (2.0 * REACH) + 0.5,
        0.5 - hit.y / HEIGHT,
    ) * SIZE;
    place.is_finite().then_some(place)
}

/// Where in a picture of `size` a place on the deck is seen.
#[cfg(test)]
pub(crate) fn seen_at(place: Vec2, size: Vec2) -> Vec2 {
    let share = place / SIZE - 0.5;
    let (sin, cos) = (share.x * 2.0 * REACH).sin_cos();
    let on_deck = Vec3::new(RADIUS * sin, -share.y * HEIGHT, -RADIUS * cos);
    let aspect = size.x / size.y;
    let seen = placement(aspect).transform_point(on_deck);
    let half = (FIELD_OF_VIEW / 2.0).tan();
    let across = seen.xy() / -seen.z / Vec2::new(aspect * half, -half);
    (across + 1.0) / 2.0 * size
}

/// Whether a place found by [`strike`] is on the deck itself.
pub(crate) fn contains(place: Vec2) -> bool {
    place.cmpge(Vec2::ZERO).all() && place.cmplt(SIZE).all()
}

/// Strips that bend around the axis of the deck.
#[derive(Default)]
struct Strips {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    triangles: Vec<u16>,
}

impl Strips {
    const COLUMNS: u16 = 64;

    /// Adds an upright strip between two angles, from one height to a lower one.
    fn add(&mut self, angles: [f32; 2], [upper, lower]: [f32; 2]) {
        self.bend(angles, |_| [upper, lower].map(|y| Vec2::new(y, RADIUS)));
    }

    /// Adds a strip between two angles. `edges` gives the height and the distance
    /// from the axis of both its edges, at each share of the way.
    fn bend(&mut self, [from, to]: [f32; 2], edges: impl Fn(f32) -> [Vec2; 2]) {
        for column in 0..=Self::COLUMNS {
            let share = f32::from(column) / f32::from(Self::COLUMNS);
            let (sin, cos) = (from + (to - from) * share).sin_cos();
            let first = self.positions.len() as u16;
            for (edge, v) in edges(share).into_iter().zip([0.0, 1.0]) {
                self.positions.push([edge.y * sin, edge.x, -edge.y * cos]);
                self.uvs.push([share, v]);
            }
            if column < Self::COLUMNS {
                self.triangles
                    .extend([0, 1, 2, 2, 1, 3].map(|corner| first + corner));
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U16(self.triangles))
    }
}

/// The surface with the panels.
pub(crate) fn face() -> Mesh {
    let mut strips = Strips::default();
    let half = HEIGHT / 2.0;
    strips.add([-REACH, REACH], [half, -half]);
    strips.mesh()
}

/// The rim around the panels, open where they are.
pub(crate) fn rim() -> Mesh {
    let mut strips = Strips::default();
    let (inner, outer) = (HEIGHT / 2.0, HEIGHT / 2.0 + RIM);
    let (reach, beyond) = (REACH, REACH + RIM / RADIUS);
    strips.add([-beyond, beyond], [outer, inner]);
    strips.add([-beyond, beyond], [-inner, -outer]);
    strips.add([-beyond, -reach], [inner, -inner]);
    strips.add([reach, beyond], [inner, -inner]);
    strips.mesh()
}

/// The top of the rim, which shows how thick the deck is.
pub(crate) fn ledge() -> Mesh {
    let mut strips = Strips::default();
    let (top, beyond) = (HEIGHT / 2.0 + RIM, REACH + RIM / RADIUS);
    strips.bend([-beyond, beyond], |share| {
        // Thinner toward the ends, where it would stick out.
        let depth = DEPTH * (1.0 - (share * 2.0 - 1.0).powi(4));
        [RADIUS + depth, RADIUS].map(|radius| Vec2::new(top, radius))
    });
    strips.mesh()
}
