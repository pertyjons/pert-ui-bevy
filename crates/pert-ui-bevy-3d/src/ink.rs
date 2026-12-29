//! Colors, gradients and pictures of the scene.

use crate::{SolidError, material::SolidMaterial};
use bevy_asset::{Assets, RenderAssetUsages};
use bevy_ecs::system::{ResMut, SystemParam};
use bevy_image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy_math::{Vec2, Vec4};
use bevy_mesh::Mesh;
use bevy_render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pert_ui_scene::{
    Color, DisplayList, FrameMapping, Gradient, GradientExtend, GradientGeometry, ImageSampling,
    MaskImage, Paint, Point, RasterImage, RecordedPaint, Viewport,
};

/// Texels in the image of a gradient. `solid.wesl` knows the number.
const RAMP_WIDTH: u16 = 256;

/// Straight-alpha linear channels.
type Rgba = [f32; 4];

/// How a gradient runs over a mesh, from the middle of that with y down. The
/// numbers are bits.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Course {
    shape: CourseShape,
    extend: GradientExtend,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum CourseShape {
    /// Start and axis.
    Linear([u32; 4]),
    /// Center, radii and the share of them where it begins.
    Radial([u32; 4], u32),
    /// Center, and start and length in turns.
    Sweep([u32; 4]),
}

/// A course as `solid.wesl` wants it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CourseValues {
    pub(crate) kind: u32,
    pub(crate) place: Vec4,
    pub(crate) inner: f32,
}

impl Course {
    pub(crate) fn values(self) -> CourseValues {
        let vector = |bits: [u32; 4]| Vec4::from_array(bits.map(f32::from_bits));
        let (kind, place, inner) = match self.shape {
            CourseShape::Linear(place) => (1, place, 0),
            CourseShape::Radial(place, inner) => (2, place, inner),
            CourseShape::Sweep(place) => (3, place, 0),
        };
        let extend = match self.extend {
            GradientExtend::Pad => 0,
            GradientExtend::Repeat => 4,
            GradientExtend::Reflect => 8,
        };
        CourseValues {
            kind: kind + extend,
            place: vector(place),
            inner: f32::from_bits(inner),
        }
    }
}

/// A gradient in the window.
#[derive(Clone, Debug)]
pub(crate) struct Shade(Gradient);

impl Shade {
    pub(crate) fn ramp_key(&self) -> u64 {
        self.0.ramp_key()
    }

    /// Whether it has the colors of `other`, wherever they are.
    pub(crate) fn same_ramp(&self, other: &Self) -> bool {
        self.0.space() == other.0.space() && self.0.stops() == other.0.stops()
    }

    /// `None` for geometry that this crate does not know.
    pub(crate) fn course(&self, middle: Vec2) -> Option<Course> {
        let size = |[x, y]: [f64; 2]| Vec2::new(x as f32, y as f32);
        let place = |at: [f64; 2]| size(at) - middle;
        let bits = |a: Vec2, b: Vec2| [a.x, a.y, b.x, b.y].map(f32::to_bits);
        let shape = match self.0.geometry() {
            GradientGeometry::Linear { start, axis } => {
                CourseShape::Linear(bits(place(start), size(axis)))
            }
            GradientGeometry::Radial {
                center,
                radii,
                inner,
            } => CourseShape::Radial(bits(place(center), size(radii)), inner.to_bits()),
            GradientGeometry::Sweep {
                center,
                start_degrees,
                sweep_degrees,
            } => CourseShape::Sweep(bits(
                place(center),
                Vec2::new(start_degrees, sweep_degrees) / 360.0,
            )),
            _ => return None,
        };
        Some(Course {
            shape,
            extend: self.0.extend(),
        })
    }

    /// The colors from the start to the end, mixed as `pert-ui` mixes them.
    pub(crate) fn ramp(&self) -> Result<Image, SolidError> {
        let width = f32::from(RAMP_WIDTH);
        let ends = (Point::default(), Point::new(width, 0.0)?);
        let stops = self.0.stops();
        let straight = Gradient::linear(ends.0, ends.1, stops)?.with_space(self.0.space());
        let viewport = Viewport::new(width, 1.0, 1.0)?;
        let frame = FrameMapping::new(u32::from(RAMP_WIDTH), 1, viewport)?;
        let mapping = straight.prepare(&frame)?;
        let pixels = (0..u32::from(RAMP_WIDTH)).flat_map(|x| {
            let [red, green, blue, alpha] = straight.sample(mapping, x, 0);
            let encode = |channel: f32| pert_ui_scene::srgb_encode(channel / alpha.max(1e-4));
            let alpha = (alpha * 255.0).round() as u8;
            [encode(red), encode(green), encode(blue), alpha]
        });
        let mut image = Image::new(
            size(u32::from(RAMP_WIDTH), 1),
            TextureDimension::D2,
            pixels.collect(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        Ok(image)
    }

    fn alphas(&self) -> impl Iterator<Item = f32> {
        self.0.stops().iter().map(|(_, color)| color.alpha())
    }
}

/// What a form is painted with.
#[derive(Clone, Debug)]
pub(crate) enum Ink {
    Plain(Rgba),
    Shaded(Shade),
}

impl Ink {
    /// `None` for paints that this crate does not know.
    pub(crate) fn new(scene: &DisplayList, paint: RecordedPaint) -> Option<Self> {
        match paint {
            Paint::Solid(color) => Some(Self::Plain(color.channels())),
            Paint::Gradient(id) => {
                let shade = Shade(scene.gradient(id)?.clone());
                shade.course(Vec2::ZERO).map(|_| Self::Shaded(shade))
            }
            _ => None,
        }
    }

    pub(crate) const fn shade(&self) -> Option<&Shade> {
        match self {
            Self::Plain(_) => None,
            Self::Shaded(shade) => Some(shade),
        }
    }

    /// The color that a gradient or a picture is multiplied by.
    pub(crate) const fn tint(&self) -> Rgba {
        match self {
            Self::Plain(color) => *color,
            Self::Shaded(_) => [1.0; 4],
        }
    }

    /// The color of all of it, or of its start.
    pub(crate) fn main_color(&self) -> Option<Color> {
        match self {
            Self::Plain([red, green, blue, alpha]) => {
                Color::from_linear(*red, *green, *blue, *alpha).ok()
            }
            Self::Shaded(shade) => shade.0.stops().first().map(|(_, color)| *color),
        }
    }

    pub(crate) fn least_alpha(&self) -> f32 {
        match self {
            Self::Plain(color) => color[3],
            Self::Shaded(shade) => shade.alphas().fold(1.0, f32::min),
        }
    }

    pub(crate) fn is_invisible(&self) -> bool {
        match self {
            Self::Plain(color) => color[3] <= 0.0,
            Self::Shaded(shade) => shade.alphas().all(|alpha| alpha <= 0.0),
        }
    }
}

pub(crate) fn coverage_image(mask: &MaskImage) -> Image {
    let mut levels = vec![mask.pixels().to_vec()];
    let (mut width, mut height) = (mask.width(), mask.height());
    // Smaller copies keep text calm from afar.
    while width.max(height) > 1 {
        let (from, above) = (width as usize, height as usize);
        (width, height) = ((width / 2).max(1), (height / 2).max(1));
        let Some(last) = levels.last() else { break };
        let texel = |x: usize, y: usize| {
            let at =
                |x: usize, y: usize| u32::from(last[y.min(above - 1) * from + x.min(from - 1)]);
            let (x, y) = (x * 2, y * 2);
            let sum = at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1);
            u8::try_from((sum + 2) / 4).unwrap_or(u8::MAX)
        };
        let rows = 0..height as usize;
        let level = rows.flat_map(|y| (0..width as usize).map(move |x| (x, y)));
        let level = level.map(|(x, y)| texel(x, y)).collect();
        levels.push(level);
    }
    let count = levels.len() as u32;
    // `Image::new` wants the size of the first level alone.
    let mut image = Image::new_uninit(
        size(mask.width(), mask.height()),
        TextureDimension::D2,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(levels.concat());
    image.texture_descriptor.mip_level_count = count;
    image.sampler = sampler(ImageFilterMode::Linear);
    image
}

pub(crate) fn color_image(source: &RasterImage, sampling: ImageSampling) -> Image {
    let mut image = Image::new(
        size(source.width(), source.height()),
        TextureDimension::D2,
        source.pixels().to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = match sampling {
        ImageSampling::Nearest => ImageSampler::nearest(),
        _ => sampler(ImageFilterMode::Linear),
    };
    image
}

/// Sharp also where the interface is seen from the side.
fn sampler(filter: ImageFilterMode) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: filter,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::default()
    })
}

const fn size(width: u32, height: u32) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

/// The stores that the interface puts its assets in.
#[derive(SystemParam)]
pub(crate) struct Stores<'w> {
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
    pub(crate) materials: ResMut<'w, Assets<SolidMaterial>>,
    pub(crate) images: ResMut<'w, Assets<Image>>,
}
