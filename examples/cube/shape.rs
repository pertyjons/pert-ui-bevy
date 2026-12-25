//! The shape of the cube, and which place on it a ray hits.
//!
//! One function bends every point of the cube. The mesh and the search for hits
//! use the same grid of bent points, so a control is hit where it is seen.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Squares along each edge of a face.
const STEPS: u16 = 24;
/// How far a screen lies outside the body, so that the body does not cover it.
const GAP: f32 = 0.004;

/// The sides that carry a panel, in the order they pass by.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Side {
    Shape,
    Color,
    Motion,
    Surface,
}

impl Side {
    pub(crate) const ALL: [Self; 4] = [Self::Shape, Self::Color, Self::Motion, Self::Surface];

    /// Its place among the panels in the texture, from the left.
    pub(crate) const fn column(self) -> u8 {
        match self {
            Self::Shape => 0,
            Self::Color => 1,
            Self::Motion => 2,
            Self::Surface => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Face {
    Side(Side),
    Top,
    Bottom,
}

impl Face {
    const ALL: [Self; 6] = [
        Self::Side(Side::Shape),
        Self::Side(Side::Color),
        Self::Side(Side::Motion),
        Self::Side(Side::Surface),
        Self::Top,
        Self::Bottom,
    ];

    /// The point at `place` on the cube before it is bent. `place` runs from the
    /// upper left corner to one at the lower right.
    fn point(self, place: Vec2) -> Vec3 {
        let (right, up) = match self {
            Self::Side(side) => {
                let turn = Quat::from_rotation_y(f32::from(side.column()) * FRAC_PI_2);
                (turn * Vec3::X, Vec3::Y)
            }
            Self::Top => (Vec3::X, Vec3::NEG_Z),
            Self::Bottom => (Vec3::X, Vec3::Z),
        };
        right.cross(up) + right * (place.x * 2.0 - 1.0) + up * (1.0 - place.y * 2.0)
    }
}

use std::f32::consts::FRAC_PI_2;

/// How the cube is bent. The numbers go from 0, or -1, to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Shape {
    /// Turns the top one way and the bottom the other.
    pub(crate) twist: f32,
    /// Turns what is far from the axis more than what is near it.
    pub(crate) swirl: f32,
    /// From a cube toward a ball.
    pub(crate) roundness: f32,
    /// Strength of the waves that run through the cube.
    pub(crate) pulse: f32,
    /// How far the waves have come, in radians.
    pub(crate) phase: f32,
}

/// A place on a face that a ray hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hit {
    pub(crate) face: Face,
    /// From the upper left corner to one at the lower right.
    pub(crate) place: Vec2,
}

impl Shape {
    fn bend(&self, point: Vec3) -> Vec3 {
        let round = point.lerp(point.normalize_or_zero() * 1.3, self.roundness * 0.7);
        let from_axis = round.xz().length();
        let turn = self.twist * round.y * 0.6 + self.swirl * (from_axis - 1.0) * 1.4;
        let wave = 1.0 + self.pulse * 0.13 * (self.phase + round.y * 2.5).sin();
        Quat::from_rotation_y(turn) * (round * Vec3::new(wave, 1.0, wave))
    }

    fn at(&self, face: Face, place: Vec2) -> Vec3 {
        self.bend(face.point(place))
    }

    /// How the surface runs to the right and downward around `place`.
    fn slopes(&self, face: Face, place: Vec2) -> (Vec3, Vec3) {
        const NEAR: f32 = 0.002;
        let slope =
            |step: Vec2| (self.at(face, place + step) - self.at(face, place - step)) / (2.0 * NEAR);
        (slope(Vec2::X * NEAR), slope(Vec2::Y * NEAR))
    }

    fn normal(&self, face: Face, place: Vec2) -> Vec3 {
        let (right, down) = self.slopes(face, place);
        down.cross(right).normalize_or_zero()
    }

    /// The whole cube.
    pub(crate) fn body(&self) -> Mesh {
        self.mesh(&Face::ALL, 0.0)
    }

    /// The sides with panels, a little outside the body.
    pub(crate) fn screens(&self) -> Mesh {
        self.mesh(&Side::ALL.map(Face::Side), GAP)
    }

    fn mesh(&self, faces: &[Face], gap: f32) -> Mesh {
        let (mut points, mut normals, mut places, mut colors) = (vec![], vec![], vec![], vec![]);
        let mut triangles = Vec::new();
        for face in faces {
            let first = points.len() as u16;
            for place in grid() {
                let normal = self.normal(*face, place);
                points.push(self.at(*face, place) + normal * gap);
                normals.push(normal);
                let (in_texture, shade) = match face {
                    Face::Side(side) => (panel_place(*side, place), 1.0),
                    // Rings, for a swirl to be seen in.
                    Face::Top | Face::Bottom => {
                        let out = (place - 0.5).abs().max_element() * f32::from(STEPS);
                        (place, if out as u16 % 4 < 2 { 1.0 } else { 0.45 })
                    }
                };
                places.push(in_texture);
                colors.push([shade, shade, shade, 1.0]);
            }
            triangles.extend(corners().flatten().map(|corner| first + corner));
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U16(triangles))
    }

    /// What the ray hits first, with both in the space of the cube.
    pub(crate) fn strike(&self, ray: &Ray3d) -> Option<Hit> {
        let hits = Face::ALL
            .into_iter()
            .filter_map(|face| Some((face, self.strike_face(face, ray)?)));
        let nearest = hits.min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0))?;
        let (face, (_, place)) = nearest;
        Some(Hit { face, place })
    }

    /// Distance to and place on `face`, seen from outside.
    fn strike_face(&self, face: Face, ray: &Ray3d) -> Option<(f32, Vec2)> {
        let places: Vec<Vec2> = grid().collect();
        let points: Vec<Vec3> = places.iter().map(|place| self.at(face, *place)).collect();
        corners()
            .filter_map(|triangle| {
                let [a, b, c] = triangle.map(usize::from);
                let (distance, along_b, along_c) =
                    strike_triangle(ray, [points[a], points[b], points[c]])?;
                let place = places[a]
                    + (places[b] - places[a]) * along_b
                    + (places[c] - places[a]) * along_c;
                Some((distance, place))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// Place in the texture with all panels.
fn panel_place(side: Side, place: Vec2) -> Vec2 {
    let count = Side::ALL.len() as f32;
    Vec2::new((f32::from(side.column()) + place.x) / count, place.y)
}

fn grid() -> impl Iterator<Item = Vec2> {
    let share = |step| f32::from(step) / f32::from(STEPS);
    (0..=STEPS).flat_map(move |y| (0..=STEPS).map(move |x| Vec2::new(share(x), share(y))))
}

/// Corners of the triangles between the points of [`grid`].
fn corners() -> impl Iterator<Item = [u16; 3]> {
    const ROW: u16 = STEPS + 1;
    (0..STEPS).flat_map(|y| {
        (0..STEPS).flat_map(move |x| {
            let corner = y * ROW + x;
            [
                [corner, corner + ROW, corner + 1],
                [corner + 1, corner + ROW, corner + ROW + 1],
            ]
        })
    })
}

/// Distance along the ray, and the shares of the way to the second and third
/// corner. `None` also from behind.
fn strike_triangle(ray: &Ray3d, [a, b, c]: [Vec3; 3]) -> Option<(f32, f32, f32)> {
    // Lets neighbors overlap a little, or a ray could slip between them.
    const SLACK: f32 = 1e-5;
    let (to_b, to_c) = (b - a, c - a);
    let across = ray.direction.cross(to_c);
    let facing = to_b.dot(across);
    if facing <= 1e-9 {
        return None;
    }
    let from_a = ray.origin - a;
    let along_b = from_a.dot(across) / facing;
    let around = from_a.cross(to_b);
    let along_c = ray.direction.dot(around) / facing;
    let distance = to_c.dot(around) / facing;
    let inside = along_b >= -SLACK && along_c >= -SLACK && along_b + along_c <= 1.0 + SLACK;
    (inside && distance > 0.0).then_some((distance, along_b, along_c))
}

/// A panel as it was when a button was pressed on it.
///
/// A drag is followed on this and not on the cube, since the control that is
/// dragged may bend the cube under the pointer. The surface goes on flat beyond
/// the panel, so that a drag can leave it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grip {
    shape: Shape,
    pub(crate) cube: Transform,
    pub(crate) side: Side,
    place: Vec2,
}

impl Grip {
    pub(crate) const fn new(shape: Shape, cube: Transform, side: Side, place: Vec2) -> Self {
        Self {
            shape,
            cube,
            side,
            place,
        }
    }

    /// The place on the panel, or beside it, that a ray in the scene hits.
    pub(crate) fn follow(&self, ray: &Ray3d) -> Option<Vec2> {
        let ray = into_cube(ray, &self.cube)?;
        let face = Face::Side(self.side);
        if let Some((_, place)) = self.shape.strike_face(face, &ray) {
            return Some(place);
        }
        let origin = self.shape.at(face, self.place);
        let (right, down) = self.shape.slopes(face, self.place);
        let normal = down.cross(right);
        let toward = ray.direction.dot(normal);
        if toward >= -1e-4 {
            return None;
        }
        let distance = (origin - ray.origin).dot(normal) / toward;
        let away = ray.origin + *ray.direction * distance - origin;
        // The slopes need not be at right angles.
        let size = normal.length_squared();
        let moved = Vec2::new(
            down.cross(away).dot(normal) / size,
            away.cross(right).dot(normal) / size,
        );
        Some((self.place + moved).clamp(Vec2::splat(-2.0), Vec2::splat(3.0)))
    }
}

/// `ray` as seen from a cube at `cube`, which is not scaled.
pub(crate) fn into_cube(ray: &Ray3d, cube: &Transform) -> Option<Ray3d> {
    let back = cube.rotation.inverse();
    let direction = Dir3::new(back * *ray.direction).ok()?;
    Some(Ray3d::new(
        back * (ray.origin - cube.translation),
        direction,
    ))
}

/// Where a place on a side is in the scene.
#[cfg(test)]
pub(crate) fn seen_at(shape: &Shape, cube: &Transform, side: Side, place: Vec2) -> Vec3 {
    cube.transform_point(shape.at(Face::Side(side), place))
}
