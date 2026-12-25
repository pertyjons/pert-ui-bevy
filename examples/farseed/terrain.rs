//! Height and color of a world's surface, and the meshes made from them.

use super::survey::{Climate, Survey, WorldSettings};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use std::collections::BTreeSet;

/// Height of the highest possible peak above the sea, in planet radii.
const MAX_RELIEF: f32 = 0.09;
/// Points of the elevation profile around the equator.
pub(crate) const PROFILE_POINTS: usize = 180;

/// Colors by elevation, from the sea bed to the peaks, as sRGB hex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bands {
    pub(crate) deep: [u8; 3],
    pub(crate) shallow: [u8; 3],
    pub(crate) shore: [u8; 3],
    pub(crate) land: [u8; 3],
    pub(crate) rock: [u8; 3],
    pub(crate) peak: [u8; 3],
    /// Tint of the atmosphere.
    pub(crate) air: [u8; 3],
}

impl Climate {
    pub(crate) const fn bands(self) -> Bands {
        match self {
            Self::Temperate => Bands {
                deep: [9, 30, 66],
                shallow: [28, 96, 128],
                shore: [196, 178, 128],
                land: [58, 104, 52],
                rock: [104, 92, 78],
                peak: [238, 242, 246],
                air: [104, 170, 255],
            },
            Self::Desert => Bands {
                deep: [48, 62, 70],
                shallow: [94, 124, 118],
                shore: [226, 192, 138],
                land: [204, 138, 78],
                rock: [138, 76, 48],
                peak: [240, 214, 172],
                air: [255, 188, 120],
            },
            Self::Frozen => Bands {
                deep: [22, 48, 84],
                shallow: [92, 146, 178],
                shore: [170, 196, 210],
                land: [206, 220, 230],
                rock: [120, 138, 158],
                peak: [250, 252, 255],
                air: [170, 214, 255],
            },
            Self::Volcanic => Bands {
                deep: [255, 96, 20],
                shallow: [206, 48, 14],
                shore: [64, 34, 30],
                land: [46, 42, 46],
                rock: [84, 74, 74],
                peak: [150, 140, 134],
                air: [255, 122, 76],
            },
            Self::Exotic => Bands {
                deep: [38, 18, 70],
                shallow: [96, 58, 142],
                shore: [224, 170, 190],
                land: [36, 128, 122],
                rock: [92, 66, 112],
                peak: [240, 226, 180],
                air: [186, 132, 255],
            },
        }
    }
}

fn linear([r, g, b]: [u8; 3]) -> Vec3 {
    let color = LinearRgba::from(Srgba::rgb_u8(r, g, b));
    Vec3::new(color.red, color.green, color.blue)
}

/// Samples the surface of one world. Directions are unit vectors.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Terrain {
    seed: u32,
    settings: WorldSettings,
    bands: Bands,
}

impl Terrain {
    pub(crate) fn new(survey: &Survey, settings: WorldSettings) -> Self {
        Self {
            seed: survey.seed.get().wrapping_mul(0x9E37_79B1),
            settings,
            bands: survey.climate.bands(),
        }
    }

    /// Elevation relative to the sea: negative on the sea bed, at most about 1.
    pub(crate) fn elevation(&self, direction: Vec3) -> f32 {
        // Bends the coordinates first, which breaks up the regular noise.
        let warp = Vec3::new(
            noise(self.seed ^ 1, direction * 2.1),
            noise(self.seed ^ 2, direction * 2.1),
            noise(self.seed ^ 3, direction * 2.1),
        );
        let at = direction * 1.7 + warp * 0.45;
        let gain = 0.32 + 0.26 * self.settings.detail;
        let (mut height, mut weight, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
        for octave in 0..6 {
            height += weight * noise(self.seed ^ (16 + octave), at * scale);
            total += weight;
            weight *= gain;
            scale *= 2.03;
        }
        // The noise rarely reaches its limits, so it is stretched.
        (height / total * 1.7).clamp(-1.0, 1.0) - (self.settings.sea * 1.6 - 0.8)
    }

    /// Distance from the center, in planet radii.
    pub(crate) fn radius(&self, direction: Vec3) -> f32 {
        1.0 + MAX_RELIEF * self.settings.relief * self.elevation(direction).max(0.0).powf(1.4)
    }

    fn color(&self, direction: Vec3, elevation: f32) -> Vec3 {
        let b = &self.bands;
        let step = |from: f32, to: f32| ((elevation - from) / (to - from)).clamp(0.0, 1.0);
        // The bands overlap by more than the distance between two vertices, or
        // narrow ones such as the shore would show as a row of dots.
        let ground = linear(b.deep)
            .lerp(linear(b.shallow), step(-0.33, -0.04))
            .lerp(linear(b.shore), step(-0.03, 0.03) * 0.7)
            .lerp(linear(b.land), step(0.02, 0.10))
            .lerp(linear(b.rock), step(0.30, 0.52))
            .lerp(linear(b.peak), step(0.66, 0.82));
        // A ragged polar cap, lower on high ground.
        let edge = noise(self.seed ^ 7, direction * 6.0) * 0.06 + elevation.max(0.0) * 0.12;
        let cap = (direction.y.abs() + edge - (1.0 - self.settings.ice)) / 0.04;
        ground.lerp(Vec3::splat(0.86), cap.clamp(0.0, 1.0))
    }

    /// Elevations at evenly spaced points around the equator.
    pub(crate) fn profile(&self) -> Vec<f32> {
        (0..PROFILE_POINTS)
            .map(|point| {
                let angle = point as f32 / PROFILE_POINTS as f32 * std::f32::consts::TAU;
                self.elevation(Vec3::new(angle.cos(), 0.0, angle.sin()))
            })
            .collect()
    }

    /// Share of the surface above the sea, from 0 through 1.
    pub(crate) fn land_share(&self, globe: &Globe) -> f32 {
        let land = globe
            .directions
            .iter()
            .filter(|direction| self.elevation(**direction) > 0.0)
            .count();
        land as f32 / globe.directions.len().max(1) as f32
    }

    pub(crate) fn surface_mesh(&self, globe: &Globe) -> Mesh {
        const STEP: f32 = 0.012;
        let count = globe.directions.len();
        let mut positions = Vec::with_capacity(count);
        let mut normals = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        for &direction in &globe.directions {
            let elevation = self.elevation(direction);
            let position = direction * self.radius(direction);
            let normal = if elevation <= 0.0 {
                direction
            } else {
                let (side, up) = direction.any_orthonormal_pair();
                let [a, b] = [side, up].map(|offset| {
                    let near = (direction + offset * STEP).normalize();
                    near * self.radius(near) - position
                });
                a.cross(b).normalize_or(direction)
            };
            positions.push(position.to_array());
            normals.push(normal.to_array());
            colors.push(self.color(direction, elevation).extend(1.0).to_array());
        }
        triangles(globe, positions, normals, colors)
    }

    /// How opaque the clouds are in each direction of `globe`. The setting is the
    /// share of the sky they cover, as the directions are evenly spread.
    pub(crate) fn cloud_opacities(&self, globe: &Globe) -> Vec<f32> {
        let density: Vec<_> = globe
            .directions
            .iter()
            .map(|&direction| {
                // Stretched along the equator, like weather bands.
                let at = direction * Vec3::new(2.6, 5.2, 2.6);
                let bend = noise(self.seed ^ 40, at * 0.7);
                noise(self.seed ^ 41, at + bend) * 0.65
                    + noise(self.seed ^ 42, at * 2.6 + bend) * 0.35
                    + noise(self.seed ^ 43, at * 6.1) * 0.15
            })
            .collect();
        let mut ordered = density.clone();
        ordered.sort_by(f32::total_cmp);
        let clear = ((1.0 - self.settings.clouds) * ordered.len() as f32) as usize;
        let Some(&edge) = ordered.get(clear) else {
            return vec![0.0; density.len()];
        };
        density
            .into_iter()
            .map(|density| {
                if density < edge {
                    0.0
                } else {
                    (0.1 + (density - edge) * 4.5).min(0.94)
                }
            })
            .collect()
    }

    pub(crate) fn cloud_mesh(&self, globe: &Globe) -> Mesh {
        let colors = self
            .cloud_opacities(globe)
            .into_iter()
            .map(|opacity| [1.0, 1.0, 1.0, opacity])
            .collect();
        let positions = globe.directions.iter().map(|d| (d * 1.03).to_array());
        let normals = globe.directions.iter().map(|d| d.to_array());
        triangles(globe, positions.collect(), normals.collect(), colors)
    }

    /// The clouds as short strokes from west to east, for the look without
    /// surfaces.
    pub(crate) fn cloud_strokes(&self, globe: &Globe) -> Mesh {
        const HALF: f32 = 0.013;
        let positions: Vec<_> = globe
            .directions
            .iter()
            .zip(self.cloud_opacities(globe))
            .filter(|(_, opacity)| *opacity > 0.0)
            .flat_map(|(&direction, _)| {
                let east = Vec3::Y.cross(direction).normalize_or_zero() * HALF;
                [direction - east, direction + east].map(|end| (end * 1.05).to_array())
            })
            .collect();
        Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    }
}

fn triangles(
    globe: &Globe,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(globe.triangles.clone()))
}

/// Evenly spread directions and the triangles between them.
#[derive(Clone, Debug)]
pub(crate) struct Globe {
    directions: Vec<Vec3>,
    triangles: Vec<u32>,
}

impl Globe {
    /// # Errors
    /// Fails if Bevy refuses the number of subdivisions, 80 or more.
    pub(crate) fn new(subdivisions: u32) -> Result<Self> {
        let mesh = Sphere::new(1.0).mesh().ico(subdivisions)?;
        let directions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|positions| positions.as_float3())
            .ok_or("a sphere mesh has positions")?
            .iter()
            .map(|&position| Vec3::from(position).normalize_or(Vec3::Y))
            .collect();
        let triangles = mesh
            .indices()
            .ok_or("an icosphere is indexed")?
            .iter()
            .map(|index| index as u32)
            .collect();
        Ok(Self {
            directions,
            triangles,
        })
    }

    /// The edges of the triangles, at the distance from the center `radius` gives
    /// for each direction. Lines just outside a solid surface are hidden by it on
    /// the far side.
    pub(crate) fn wire_mesh(&self, radius: impl Fn(Vec3) -> f32) -> Mesh {
        let positions: Vec<[f32; 3]> = self
            .directions
            .iter()
            .map(|&direction| (direction * radius(direction)).to_array())
            .collect();
        let edges: BTreeSet<[u32; 2]> = self
            .triangles
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
            .map(|[a, b]| [a.min(b), a.max(b)])
            .collect();
        Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_indices(Indices::U32(edges.into_iter().flatten().collect()))
    }
}

/// Smooth noise from -1 through 1.
fn noise(seed: u32, at: Vec3) -> f32 {
    let cell = at.floor();
    let inside = at - cell;
    let blend = inside * inside * inside * (inside * (inside * 6.0 - 15.0) + 10.0);
    let cell = cell.as_ivec3();
    let corner = |x: i32, y: i32, z: i32| {
        let hash = hash(seed, cell + IVec3::new(x, y, z));
        // One of twelve gradients toward the edges of a cube.
        let offset = inside - Vec3::new(x as f32, y as f32, z as f32);
        let h = hash & 15;
        let u = if h < 8 { offset.x } else { offset.y };
        let v = if h < 4 {
            offset.y
        } else if h == 12 || h == 14 {
            offset.x
        } else {
            offset.z
        };
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    };
    let x = |y, z| corner(0, y, z).lerp(corner(1, y, z), blend.x);
    let y = |z| x(0, z).lerp(x(1, z), blend.y);
    y(0).lerp(y(1), blend.z)
}

fn hash(seed: u32, cell: IVec3) -> u32 {
    let mut h = seed
        ^ (cell.x as u32).wrapping_mul(0x8DA6_B343)
        ^ (cell.y as u32).wrapping_mul(0xD816_3841)
        ^ (cell.z as u32).wrapping_mul(0xCB1A_B31F);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    h ^ h >> 15
}
