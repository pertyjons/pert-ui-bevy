//! The meshes that the interface is built of.
//!
//! All lengths are logical pixels, with x to the right, y up and z toward the
//! viewer. A form lies around the origin and stands on z = 0.

use crate::stack::Area;
use bevy_asset::RenderAssetUsages;
use bevy_math::{Vec2, Vec3};
use bevy_mesh::{Indices, Mesh, PrimitiveTopology};
use pert_ui_scene::{CornerKind, CornerPosition, QuarterTurn, Shape};
use std::f32::consts::{FRAC_PI_2, PI};

/// Parts that a round corner is divided into.
const CORNER_PARTS: u8 = 6;
/// Parts that the cross section of a tube is divided into.
const TUBE_PARTS: usize = 8;
/// The largest angle, in degrees, that a straight part of an arc takes.
const ARC_PART: f32 = 6.0;
/// How far a chamfer goes in and down at most.
const CHAMFER: f32 = 1.6;
/// How much of its size a cut corner loses for each pixel its box shrinks, which
/// keeps the cut edge as far from the old one as the other edges are: 2 - √2.
const CUT_LOSS: f32 = 2.0 - std::f32::consts::SQRT_2;

/// A length in steps of 1/256 pixel, so that forms can be compared and hashed.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Step(i32);

impl Step {
    fn new(value: f32) -> Self {
        Self((value * 256.0).round() as i32)
    }

    const fn get(self) -> f32 {
        self.0 as f32 / 256.0
    }
}

fn steps(size: Vec2) -> [Step; 2] {
    size.to_array().map(Step::new)
}

fn vector([x, y]: [Step; 2]) -> Vec2 {
    Vec2::new(x.get(), y.get())
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Turn {
    Square,
    Round(Step),
    Cut(Step),
}

/// The corners of a box, clockwise from the upper left.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Corners([Turn; 4]);

/// The sides where a clip has cut a box off.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CutSides {
    pub(crate) left: bool,
    pub(crate) top: bool,
    pub(crate) right: bool,
    pub(crate) bottom: bool,
}

impl CutSides {
    pub(crate) const fn any(self) -> bool {
        self.left || self.top || self.right || self.bottom
    }
}

impl Turn {
    const fn size(self) -> f32 {
        match self {
            Self::Square => 0.0,
            Self::Round(size) | Self::Cut(size) => size.get(),
        }
    }
}

/// Upper left, upper right, lower right and lower left corner of a box.
fn corners_of([x, y, width, height]: Area) -> [Vec2; 4] {
    [
        Vec2::new(x, y),
        Vec2::new(x + width, y),
        Vec2::new(x + width, y + height),
        Vec2::new(x, y + height),
    ]
}

/// Whether `area` has anything in a corner of `around`, whose `sizes` can be
/// negative.
pub(crate) fn reaches_corner(area: Area, around: Area, sizes: [f32; 4]) -> bool {
    let [low, _, high, _] = corners_of(area);
    let center = Vec2::new(around[0] + around[2] / 2.0, around[1] + around[3] / 2.0);
    corners_of(around)
        .into_iter()
        .zip(sizes)
        .any(|(corner, size)| {
            let inner = corner + (center - corner).signum() * size.abs();
            let (least, most) = (corner.min(inner), corner.max(inner));
            size != 0.0 && low.cmplt(most).all() && high.cmpgt(least).all()
        })
}

impl Turn {
    /// Takes away at least what a clip with a corner of `size` does, if one corner
    /// can do that and also what it did before. A cut corner has a negative size.
    /// None can be larger than `most`.
    fn cover(&mut self, size: f32, most: f32) -> bool {
        if size.abs() > most {
            return false;
        }
        if Step::new(size.abs()) == Step::new(0.0) {
            return true;
        }
        let clip = if size > 0.0 {
            Self::Round(Step::new(size))
        } else {
            Self::Cut(Step::new(-size))
        };
        let (own, size) = (self.size().min(most), size.abs());
        match (*self, clip) {
            (Self::Square, _) => *self = clip,
            (Self::Round(_), Self::Round(_)) | (Self::Cut(_), Self::Cut(_)) => {
                if own < size {
                    *self = clip;
                }
            }
            (Self::Cut(_), _) => return own >= size,
            // A round corner takes away less in its middle.
            (Self::Round(_), _) => return own * CUT_LOSS >= size,
        }
        true
    }
}

impl Corners {
    /// Takes over the corners of a clip, with `sizes` as [`Self::signed`] gives
    /// them, where `area` ends in them. Returns `false` if that is not enough to
    /// keep it inside, and then changes nothing.
    pub(crate) fn adopt(&mut self, area: Area, around: Area, sizes: [f32; 4]) -> bool {
        /// As far as a border can be from the clip inside it.
        const NEAR: f32 = 1.1;
        const EVEN: f32 = 0.1;
        const INWARD: [Vec2; 4] = [
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
        ];
        let most = area[2].min(area[3]) / 2.0;
        let mut taken = *self;
        let ends = corners_of(area).into_iter().zip(corners_of(around));
        for (i, (corner, outer)) in ends.enumerate() {
            let size = sizes[i];
            if size == 0.0 {
                continue;
            }
            let mut alone = [0.0; 4];
            alone[i] = size;
            if !reaches_corner(area, around, alone) {
                continue;
            }
            let inward = (corner - outer) * INWARD[i];
            // With the same distance both ways, a corner around the same middle fits.
            let near = inward.min_element() > -EVEN
                && inward.max_element() < NEAR
                && (inward.x - inward.y).abs() < EVEN;
            let size = if size > 0.0 {
                (size - inward.x).max(0.0)
            } else {
                (size + inward.x * 2.0).min(0.0)
            };
            if !near || !taken.0[i].cover(size, most) {
                return false;
            }
        }
        *self = taken;
        true
    }

    /// Sizes of the corners when a border of `inset` around them is taken away,
    /// for a box of `area`. Cut corners are negative.
    pub(crate) fn signed(self, area: Area, inset: f32) -> [f32; 4] {
        let most = area[2].min(area[3]) / 2.0;
        self.inset(inset).0.map(|turn| match turn {
            Turn::Square => 0.0,
            Turn::Round(size) => size.get().min(most),
            Turn::Cut(size) => -size.get().min(most),
        })
    }

    /// The corners inside a border of width `inset`.
    pub(crate) fn inset(self, inset: f32) -> Self {
        Self(self.0.map(|turn| match turn {
            Turn::Round(size) if size.get() > inset => Turn::Round(Step::new(size.get() - inset)),
            Turn::Cut(size) if size.get() > inset * CUT_LOSS => {
                Turn::Cut(Step::new(size.get() - inset * CUT_LOSS))
            }
            _ => Turn::Square,
        }))
    }

    pub(crate) const SQUARE: Self = Self([Turn::Square; 4]);

    /// The corners of `shape`.
    pub(crate) fn new(shape: Shape) -> Self {
        let places = [
            CornerPosition::TopLeft,
            CornerPosition::TopRight,
            CornerPosition::BottomRight,
            CornerPosition::BottomLeft,
        ];
        Self(places.map(|position| {
            let corner = shape.corner(position);
            let size = corner.size().get();
            match corner.kind() {
                _ if size <= 0.0 => Turn::Square,
                CornerKind::Cut => Turn::Cut(Step::new(size)),
                CornerKind::Round => Turn::Round(Step::new(size)),
                _ => Turn::Square,
            }
        }))
    }

    /// Whether a clip that leaves `seen` of `whole` goes through a corner, so that
    /// a part of its shape remains.
    pub(crate) fn are_split(self, whole: Area, seen: Area) -> bool {
        let ends = corners_of(whole).into_iter().zip(corners_of(seen));
        let sizes = self.signed(whole, 0.0);
        let cut = ends.zip(sizes).map(|((outer, corner), size)| {
            let moved = (corner - outer).abs().max_element() > 0.1;
            if moved { size } else { 0.0 }
        });
        let mut left = [0.0; 4];
        for (left, cut) in left.iter_mut().zip(cut) {
            *left = cut;
        }
        reaches_corner(seen, whole, left)
    }

    /// The same corners, but square ones beside a cut side.
    pub(crate) fn beside(mut self, cut: CutSides) -> Self {
        let gone = [
            cut.top || cut.left,
            cut.top || cut.right,
            cut.bottom || cut.right,
            cut.bottom || cut.left,
        ];
        for (turn, gone) in self.0.iter_mut().zip(gone) {
            if gone {
                *turn = Turn::Square;
            }
        }
        self
    }
}

/// Everything that decides the geometry of a mesh.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Form {
    /// A plate with a chamfered upper edge.
    Plate {
        size: [Step; 2],
        corners: Corners,
        inset: Step,
        height: Step,
    },
    /// A raised border inside the edges of its box.
    Frame {
        size: [Step; 2],
        corners: Corners,
        width: Step,
        height: Step,
    },
    /// Half a tube along an arc. Degrees run clockwise from the right.
    Tube {
        radius: Step,
        start: Step,
        sweep: Step,
        width: Step,
    },
    /// A triangle with a height.
    Prism {
        corners: [[Step; 2]; 3],
        height: Step,
    },
    /// A flat picture, and the part of it to show: left, top, right and bottom,
    /// as bits of shares of the whole.
    Picture {
        size: [Step; 2],
        part: [u32; 4],
        turn: QuarterTurn,
    },
}

impl Form {
    pub(crate) fn plate(size: Vec2, corners: Corners, inset: f32, height: f32) -> Self {
        Self::Plate {
            size: steps(size),
            corners,
            inset: Step::new(inset),
            height: Step::new(height),
        }
    }

    pub(crate) fn frame(size: Vec2, corners: Corners, width: f32, height: f32) -> Self {
        Self::Frame {
            size: steps(size),
            corners,
            width: Step::new(width),
            height: Step::new(height),
        }
    }

    pub(crate) fn tube(radius: f32, start: f32, sweep: f32, width: f32) -> Self {
        Self::Tube {
            radius: Step::new(radius),
            start: Step::new(start),
            sweep: Step::new(sweep),
            width: Step::new(width),
        }
    }

    pub(crate) fn prism(corners: [Vec2; 3], height: f32) -> Self {
        Self::Prism {
            corners: corners.map(steps),
            height: Step::new(height),
        }
    }

    pub(crate) fn picture(size: Vec2, part: [f32; 4], turn: QuarterTurn) -> Self {
        Self::Picture {
            size: steps(size),
            part: part.map(f32::to_bits),
            turn,
        }
    }
}

/// Builds `form`.
pub(crate) fn build(form: Form) -> Mesh {
    let mut solid = Solid::default();
    match form {
        Form::Plate {
            size,
            corners,
            inset,
            height,
        } => solid.plate(vector(size), corners, inset.get(), height.get()),
        Form::Frame {
            size,
            corners,
            width,
            height,
        } => solid.frame(vector(size), corners, width.get(), height.get()),
        Form::Tube {
            radius,
            start,
            sweep,
            width,
        } => solid.tube(radius.get(), start.get(), sweep.get(), width.get()),
        Form::Prism { corners, height } => solid.prism(corners.map(vector), height.get()),
        Form::Picture { size, part, turn } => {
            solid.picture(vector(size), part.map(f32::from_bits), turn);
        }
    }
    solid.mesh()
}

#[derive(Default)]
struct Solid {
    points: Vec<Vec3>,
    normals: Vec<Vec3>,
    places: Vec<[f32; 2]>,
    triangles: Vec<u32>,
}

impl Solid {
    fn point(&mut self, point: Vec3, normal: Vec3) -> u32 {
        let index = self.points.len() as u32;
        self.points.push(point);
        self.normals.push(normal);
        self.places.push([0.0; 2]);
        index
    }

    /// A surface seen from where its corners run counterclockwise.
    fn quad(&mut self, corners: [Vec3; 4]) {
        let [a, b, c, d] = corners;
        // Half of it can be missing, as at the end of a corner without size.
        let normal = ((b - a).cross(d - a) + (c - b).cross(d - c)).normalize_or(Vec3::Z);
        let [a, b, c, d] = corners.map(|corner| self.point(corner, normal));
        self.triangles.extend([a, b, c, a, c, d]);
    }

    /// The surface between two loops of equal length.
    fn strip(&mut self, from: &[Vec3], to: &[Vec3]) {
        let next = |i: usize| (i + 1) % from.len();
        for i in 0..from.len().min(to.len()) {
            self.quad([from[i], from[next(i)], to[next(i)], to[i]]);
        }
    }

    /// Fills a convex loop, seen from above.
    fn lid(&mut self, rim: &[Vec3]) {
        let middle = rim.iter().sum::<Vec3>() / rim.len() as f32;
        let middle = self.point(middle, Vec3::Z);
        let around: Vec<u32> = rim.iter().map(|p| self.point(*p, Vec3::Z)).collect();
        for (i, corner) in around.iter().enumerate() {
            let next = around[(i + 1) % around.len()];
            self.triangles.extend([middle, *corner, next]);
        }
    }

    fn plate(&mut self, size: Vec2, corners: Corners, inset: f32, height: f32) {
        let chamfer = (height * 0.35).min(CHAMFER).min(size.min_element() * 0.2);
        let shoulder = outline(size, corners, inset, height - chamfer);
        let rim = outline(size, corners, inset + chamfer, height);
        self.strip(&outline(size, corners, inset, 0.0), &shoulder);
        self.strip(&shoulder, &rim);
        self.lid(&rim);
    }

    fn frame(&mut self, size: Vec2, corners: Corners, width: f32, height: f32) {
        let outer = outline(size, corners, 0.0, height);
        let inner = outline(size, corners, width, height);
        self.strip(&outline(size, corners, 0.0, 0.0), &outer);
        self.strip(&outer, &inner);
        self.strip(&inner, &outline(size, corners, width, 0.0));
    }

    fn tube(&mut self, radius: f32, start: f32, sweep: f32, width: f32) {
        let parts = (sweep.abs() / ARC_PART).ceil().max(2.0);
        let section = |along: f32| -> Vec<Vec3> {
            let out = Vec2::from_angle(-(start + sweep * along / parts).to_radians());
            let around = (0..=TUBE_PARTS).map(|i| PI * i as f32 / TUBE_PARTS as f32);
            around
                .map(|angle| {
                    let (up, side) = angle.sin_cos();
                    (out * (radius + side * width / 2.0)).extend(up * width / 2.0)
                })
                .collect()
        };
        for i in 0..parts as u16 {
            let (mut a, mut b) = (section(f32::from(i)), section(f32::from(i) + 1.0));
            if sweep < 0.0 {
                std::mem::swap(&mut a, &mut b);
            }
            for i in 0..TUBE_PARTS {
                self.quad([a[i], a[i + 1], b[i + 1], b[i]]);
            }
        }
    }

    fn prism(&mut self, mut corners: [Vec2; 3], height: f32) {
        let [a, b, c] = corners;
        if (b - a).perp_dot(c - a) < 0.0 {
            corners.swap(1, 2);
        }
        let upper = corners.map(|corner| corner.extend(height));
        self.strip(&corners.map(|corner| corner.extend(0.0)), &upper);
        self.lid(&upper);
    }

    fn picture(&mut self, size: Vec2, [left, top, right, bottom]: [f32; 4], turn: QuarterTurn) {
        let half = size / 2.0;
        let corner = |x: f32, y: f32| Vec3::new(half.x * x, half.y * y, 0.0);
        self.quad([
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ]);
        self.places = [(left, bottom), (right, bottom), (right, top), (left, top)]
            .map(|(u, v)| turn.source(u, v))
            .to_vec();
    }

    fn mesh(self) -> Mesh {
        // Where the material finds gradients and clips.
        let flat = self.points.iter().map(|point| [point.x, -point.y]);
        let flat: Vec<[f32; 2]> = flat.collect();
        // Rays are tested against the points in the main world.
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, flat)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.places)
        .with_inserted_indices(Indices::U32(self.triangles))
    }
}

/// The edge of a box, moved inward by `inset`, counterclockwise from the right.
fn outline(size: Vec2, Corners(corners): Corners, inset: f32, z: f32) -> Vec<Vec3> {
    let half = (size / 2.0 - inset).max(Vec2::splat(0.01));
    let [top_left, top_right, bottom_right, bottom_left] = corners;
    let around = [
        (top_right, Vec2::new(1.0, 1.0), 0.0),
        (top_left, Vec2::new(-1.0, 1.0), 1.0),
        (bottom_left, Vec2::new(-1.0, -1.0), 2.0),
        (bottom_right, Vec2::new(1.0, -1.0), 3.0),
    ];
    let points = around.into_iter().flat_map(|(turn, side, quarter)| {
        // Every corner has as many points, so that outlines can be joined.
        (0..=CORNER_PARTS).map(move |i| {
            let share = f32::from(i) / f32::from(CORNER_PARTS);
            let toward = |share: f32| Vec2::from_angle((quarter + share) * FRAC_PI_2);
            let fit = |size: f32| size.clamp(0.0, half.min_element());
            let (size, from_center) = match turn {
                Turn::Square => (0.0, Vec2::ZERO),
                Turn::Round(size) => (fit(size.get() - inset), toward(share)),
                Turn::Cut(size) => (
                    fit(size.get() - inset * CUT_LOSS),
                    toward(0.0).lerp(toward(1.0), share),
                ),
            };
            (side * (half - size) + from_center * size).extend(z)
        })
    });
    points.collect()
}
