//! Colors, gradients and pictures as Bevy materials.

use bevy_asset::{Assets, Handle, RenderAssetUsages};
use bevy_color::LinearRgba;
use bevy_ecs::system::{ResMut, SystemParam};
use bevy_image::Image;
use bevy_material::AlphaMode;
use bevy_math::Vec2;
use bevy_mesh::Mesh;
use bevy_pbr::StandardMaterial;
use bevy_render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pert_ui_scene::{DisplayList, GradientGeometry, MaskImage, Paint, RasterImage, RecordedPaint};

/// From mirror at 0 to dull at 1.
const ROUGHNESS: f32 = 0.55;
/// How much light bounces off at right angles. More than this and the glare hides
/// text at some angles.
const REFLECTANCE: f32 = 0.15;
/// Alpha that one step of eight bits cannot tell from opaque.
const OPAQUE: f32 = 0.998;

/// Straight-alpha linear channels.
type Rgba = [f32; 4];

/// How a gradient runs, from the middle of the form with y down.
#[derive(Clone, Copy, Debug)]
enum Course {
    Linear {
        start: Vec2,
        axis: Vec2,
    },
    Radial {
        center: Vec2,
        radii: Vec2,
        /// The share of the radii where it begins.
        inner: f32,
    },
    /// Nowhere: the form has the mean color.
    Mean,
}

/// A gradient across a form.
#[derive(Clone, Debug)]
pub(crate) struct Shade {
    stops: Vec<(f32, Rgba)>,
    course: Course,
    ramp: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ShadeKey {
    ramp: u64,
    course: [u32; 6],
}

impl Shade {
    pub(crate) fn key(&self) -> ShadeKey {
        let course = match self.course {
            Course::Linear { start, axis } => [0.0, start.x, start.y, axis.x, axis.y, 0.0],
            Course::Radial {
                center,
                radii,
                inner,
            } => [1.0, center.x, center.y, radii.x, radii.y, inner],
            Course::Mean => [2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        };
        ShadeKey {
            ramp: self.ramp,
            course: course.map(f32::to_bits),
        }
    }

    /// The color of a point, given from the middle of the form with y up.
    ///
    /// Stops are mixed in linear light, whatever space the gradient asks for, and
    /// only the points of the mesh get their color from here.
    pub(crate) fn at(&self, point: Vec2) -> Rgba {
        let point = Vec2::new(point.x, -point.y);
        let along = match self.course {
            Course::Linear { start, axis } => {
                (point - start).dot(axis) / axis.length_squared().max(f32::EPSILON)
            }
            Course::Radial {
                center,
                radii,
                inner,
            } => (((point - center) / radii).length() - inner) / (1.0 - inner),
            Course::Mean => return self.mean(),
        };
        let before = self.stops.iter().rev().find(|(at, _)| *at <= along);
        let after = self.stops.iter().find(|(at, _)| *at > along);
        match (before, after) {
            (Some((from, a)), Some((to, b))) => {
                let share = (along - from) / (to - from);
                std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
            }
            (Some((_, color)), None) | (None, Some((_, color))) => *color,
            (None, None) => [0.0; 4],
        }
    }

    fn mean(&self) -> Rgba {
        let count = self.stops.len().max(1) as f32;
        std::array::from_fn(|i| self.stops.iter().map(|(_, color)| color[i]).sum::<f32>() / count)
    }
}

/// What a form is painted with.
#[derive(Clone, Debug)]
pub(crate) enum Ink {
    Plain(Rgba),
    Shaded(Shade),
}

impl Ink {
    /// Resolves a paint for a form around `middle` in the window. `None` for
    /// paints that this crate does not know.
    pub(crate) fn new(scene: &DisplayList, paint: RecordedPaint, middle: Vec2) -> Option<Self> {
        let gradient = match paint {
            Paint::Solid(color) => return Some(Self::Plain(color.channels())),
            Paint::Gradient(id) => scene.gradient(id)?,
            _ => return None,
        };
        let point = |[x, y]: [f64; 2]| Vec2::new(x as f32, y as f32);
        let stops = gradient.stops().iter();
        Some(Self::Shaded(Shade {
            stops: stops.map(|(at, color)| (*at, color.channels())).collect(),
            course: match gradient.geometry() {
                GradientGeometry::Linear { start, axis } => Course::Linear {
                    start: point(start) - middle,
                    axis: point(axis),
                },
                GradientGeometry::Radial {
                    center,
                    radii,
                    inner,
                } => Course::Radial {
                    center: point(center) - middle,
                    radii: point(radii),
                    inner,
                },
                _ => Course::Mean,
            },
            ramp: gradient.ramp_key(),
        }))
    }

    pub(crate) const fn shade(&self) -> Option<&Shade> {
        match self {
            Self::Plain(_) => None,
            Self::Shaded(shade) => Some(shade),
        }
    }

    /// One color for all of it.
    pub(crate) fn flat(&self) -> Rgba {
        match self {
            Self::Plain(color) => *color,
            Self::Shaded(shade) => shade.mean(),
        }
    }

    fn least_alpha(&self) -> f32 {
        match self {
            Self::Plain(color) => color[3],
            Self::Shaded(shade) => shade.stops.iter().map(|(_, c)| c[3]).fold(1.0, f32::min),
        }
    }

    pub(crate) fn is_invisible(&self) -> bool {
        match self {
            Self::Plain(color) => color[3] <= 0.0,
            Self::Shaded(shade) => shade.stops.iter().all(|(_, color)| color[3] <= 0.0),
        }
    }
}

/// The content of a picture. The keys are those the scene compares it by.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PictureKey {
    Coverage(u64),
    Color(u64),
}

/// Decides a whole material.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct MaterialKey {
    color: [u32; 4],
    blended: bool,
    picture: Option<PictureKey>,
}

impl MaterialKey {
    /// For a solid form, faded by `opacity`. A shade is in the mesh.
    pub(crate) fn solid(ink: &Ink, opacity: f32) -> Self {
        let mut color = match ink {
            Ink::Plain(color) => *color,
            Ink::Shaded(_) => [1.0; 4],
        };
        color[3] *= opacity;
        Self {
            color: color.map(f32::to_bits),
            blended: ink.least_alpha() * opacity < OPAQUE,
            picture: None,
        }
    }

    pub(crate) fn picture(picture: PictureKey, mut tint: Rgba, opacity: f32) -> Self {
        tint[3] *= opacity;
        Self {
            color: tint.map(f32::to_bits),
            blended: true,
            picture: Some(picture),
        }
    }

    pub(crate) fn build(self, picture: Option<Handle<Image>>) -> StandardMaterial {
        let [red, green, blue, alpha] = self.color.map(f32::from_bits);
        StandardMaterial {
            base_color: LinearRgba::new(red, green, blue, alpha).into(),
            // Text keeps its color in any light, to stay readable.
            unlit: picture.is_some(),
            base_color_texture: picture,
            alpha_mode: if self.blended {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            },
            perceptual_roughness: ROUGHNESS,
            reflectance: REFLECTANCE,
            ..StandardMaterial::default()
        }
    }
}

pub(crate) fn coverage_image(mask: &MaskImage) -> Image {
    let white = |alpha: &u8| [255, 255, 255, *alpha];
    let pixels = mask.pixels().iter().flat_map(white).collect();
    image(mask.width(), mask.height(), pixels)
}

pub(crate) fn color_image(source: &RasterImage) -> Image {
    // Bevy multiplies by alpha when it blends, which these pixels already are.
    let straight = source.pixels().as_chunks::<4>().0.iter().flat_map(|pixel| {
        let alpha = f32::from(pixel[3]) / 255.0;
        let channel = |i: usize| {
            let linear = pert_ui_scene::srgb_decode(pixel[i]) / alpha.max(1.0 / 255.0);
            pert_ui_scene::srgb_encode(linear.min(1.0))
        };
        [channel(0), channel(1), channel(2), pixel[3]]
    });
    image(source.width(), source.height(), straight.collect())
}

fn image(width: u32, height: u32, pixels: Vec<u8>) -> Image {
    let size = Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The stores that the interface puts its assets in.
#[derive(SystemParam)]
pub(crate) struct Stores<'w> {
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
    pub(crate) materials: ResMut<'w, Assets<StandardMaterial>>,
    pub(crate) images: ResMut<'w, Assets<Image>>,
}
