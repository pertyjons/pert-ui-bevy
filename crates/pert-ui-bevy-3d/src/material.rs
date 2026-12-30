//! The material of the interface, and what decides one.

use crate::ink::{Course, CourseValues, Ink};
use bevy_app::App;
use bevy_asset::{Asset, AssetId, AssetPath, Handle, embedded_asset, embedded_path};
use bevy_image::Image;
use bevy_material::AlphaMode;
use bevy_math::{UVec4, Vec2, Vec4};
use bevy_pbr::{Material, MaterialPlugin};
use bevy_reflect::TypePath;
use bevy_render::render_resource::{AsBindGroup, ShaderType};
use bevy_shader::ShaderRef;
use pert_ui_scene::ExternalTextureAlpha;

/// From mirror at 0 to dull at 1.
const ROUGHNESS: f32 = 0.55;
/// How much light bounces off at right angles. More than this and the glare hides
/// text at some angles.
const REFLECTANCE: f32 = 0.15;
/// Alpha that one step of eight bits cannot tell from opaque.
const OPAQUE: f32 = 0.998;
/// Rounded clips that a mesh can have. The interface seldom nests them.
pub(crate) const MOST_ROUNDS: usize = 2;

/// Mirrors `Solid` in `solid.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub(crate) struct Values {
    color: Vec4,
    clip: Vec4,
    round_boxes: [Vec4; MOST_ROUNDS],
    round_corners: [Vec4; MOST_ROUNDS],
    course: Vec4,
    details: Vec4,
    kinds: UVec4,
}

/// Lit solids and unlit pictures.
#[derive(Asset, AsBindGroup, Clone, Debug, TypePath)]
pub(crate) struct SolidMaterial {
    #[uniform(0)]
    values: Values,
    #[texture(1)]
    #[sampler(2)]
    pub(crate) picture: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    ramp: Option<Handle<Image>>,
    alpha: Alpha,
    order: f32,
}

#[cfg(test)]
impl SolidMaterial {
    /// How many rounded clips the shader applies.
    pub(crate) fn rounds(&self) -> u32 {
        self.values.kinds.z
    }

    /// How the shader changes the coverage of its picture.
    pub(crate) fn contrast(&self) -> f32 {
        self.values.details.y
    }
}

impl Material for SolidMaterial {
    fn fragment_shader() -> ShaderRef {
        AssetPath::from_path_buf(embedded_path!("solid.wesl"))
            .with_source("embedded")
            .into()
    }

    /// The prepass would write the depth of parts that a clip takes away.
    fn enable_prepass() -> bool {
        false
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.alpha {
            Alpha::Opaque => AlphaMode::Opaque,
            Alpha::Blend => AlphaMode::Blend,
            Alpha::Cut => AlphaMode::AlphaToCoverage,
        }
    }

    /// Bevy sorts blended meshes by their middle, which is wrong for text on a
    /// panel. This outweighs it.
    fn depth_bias(&self) -> f32 {
        self.order
    }
}

pub(crate) fn plugin(app: &mut App) {
    embedded_asset!(app, "solid.wesl");
    app.add_plugins(MaterialPlugin::<SolidMaterial>::default());
}

/// How a mesh hides what is behind it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Alpha {
    Opaque,
    Blend,
    /// Opaque, except where a clip takes it away.
    Cut,
}

/// The image of a picture, and how it is used.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PictureKey {
    Coverage(AssetId<Image>),
    Color(AssetId<Image>),
    External(AssetId<Image>, ExternalTextureAlpha),
}

/// A box with round or cut corners that hides what is outside it, from the
/// middle of the mesh with y down. The numbers are bits.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) struct Round {
    edges: [u32; 4],
    corners: [u32; 4],
}

impl Round {
    /// `edges` are left, top, right and bottom. A cut corner has a negative size.
    pub(crate) fn new(edges: [f32; 4], corners: [f32; 4]) -> Self {
        Self {
            edges: edges.map(f32::to_bits),
            corners: corners.map(f32::to_bits),
        }
    }
}

/// What hides parts of a mesh.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) struct Clips {
    /// Left, top, right and bottom, as bits.
    straight: Option<[u32; 4]>,
    rounds: [Option<Round>; MOST_ROUNDS],
}

impl Clips {
    pub(crate) fn set_straight(&mut self, edges: [f32; 4]) {
        self.straight = Some(edges.map(f32::to_bits));
    }

    /// Returns `false` if there are too many already.
    pub(crate) fn add_round(&mut self, round: Round) -> bool {
        let free = self.rounds.iter_mut().find(|slot| slot.is_none());
        free.map(|slot| *slot = Some(round)).is_some()
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Decides a whole material.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct MaterialKey {
    color: [u32; 4],
    ramp: Option<(AssetId<Image>, Course)>,
    picture: Option<(PictureKey, u32)>,
    clips: Clips,
    alpha: Alpha,
    /// The place in the drawing order, for blended ones.
    level: u16,
    /// Size of the interface in the world, as bits.
    reach: u32,
}

/// Where a mesh is in the drawing order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Order {
    /// More than for everything it lies on.
    pub(crate) level: u16,
    /// More than any two parts of the interface are apart in the world.
    pub(crate) reach: f32,
}

impl MaterialKey {
    /// For a mesh around `middle` in the window, faded by `opacity`. `ramp` has
    /// the colors of a shaded ink.
    pub(crate) fn new(
        ink: &Ink,
        ramp: Option<&Handle<Image>>,
        opacity: f32,
        middle: Vec2,
        clips: Clips,
        order: Order,
    ) -> Self {
        let mut color = ink.tint();
        color[3] *= opacity;
        let alpha = if ink.least_alpha() * opacity < OPAQUE {
            Alpha::Blend
        } else if clips.is_empty() {
            Alpha::Opaque
        } else {
            Alpha::Cut
        };
        Self {
            color: color.map(f32::to_bits),
            ramp: ink
                .shade()
                .and_then(|shade| Some((ramp?.id(), shade.course(middle)?))),
            picture: None,
            clips,
            alpha,
            level: 0,
            reach: 0,
        }
        .in_order(order)
    }

    /// Shows `picture` in the color of the ink. `contrast` shapes its coverage.
    pub(crate) fn with_picture(mut self, picture: PictureKey, contrast: f32, order: Order) -> Self {
        self.picture = Some((picture, contrast.to_bits()));
        // A view into a scene hides what is behind it.
        let solid = matches!(
            picture,
            PictureKey::External(_, ExternalTextureAlpha::Opaque)
        );
        if !solid {
            self.alpha = Alpha::Blend;
        }
        self.in_order(order)
    }

    fn in_order(mut self, order: Order) -> Self {
        if self.alpha == Alpha::Blend {
            self.level = order.level;
            self.reach = order.reach.to_bits();
        }
        self
    }

    /// `false` if light goes through it, or it lacks parts that its mesh has.
    pub(crate) fn casts_shadow(&self) -> bool {
        self.alpha == Alpha::Opaque && self.picture.is_none()
    }

    pub(crate) const fn picture_key(&self) -> Option<PictureKey> {
        match self.picture {
            Some((key, _)) => Some(key),
            None => None,
        }
    }

    pub(crate) fn build(
        self,
        picture: Option<Handle<Image>>,
        ramp: Option<Handle<Image>>,
    ) -> SolidMaterial {
        let vector = |bits: [u32; 4]| Vec4::from_array(bits.map(f32::from_bits));
        let rounds = self.clips.rounds.map(Option::unwrap_or_default);
        let course = self.ramp.map(|(_, course)| course.values());
        let CourseValues { kind, place, inner } = course.unwrap_or_default();
        let contrast = self.picture.map_or(0, |(_, contrast)| contrast);
        // Far outside everything.
        const OPEN: Vec4 = Vec4::new(-1e9, -1e9, 1e9, 1e9);
        SolidMaterial {
            values: Values {
                color: vector(self.color),
                clip: self.clips.straight.map_or(OPEN, vector),
                round_boxes: rounds.map(|round| vector(round.edges)),
                round_corners: rounds.map(|round| vector(round.corners)),
                course: place,
                details: Vec4::new(inner, f32::from_bits(contrast), ROUGHNESS, REFLECTANCE),
                kinds: UVec4::new(
                    kind,
                    match self.picture_key() {
                        None => 0,
                        Some(PictureKey::Coverage(_)) => 1,
                        Some(PictureKey::External(_, ExternalTextureAlpha::Opaque)) => 3,
                        Some(PictureKey::Color(..) | PictureKey::External(..)) => 2,
                    },
                    self.clips.rounds.iter().flatten().count() as u32,
                    match self.alpha {
                        Alpha::Opaque => 0,
                        Alpha::Blend => 1,
                        Alpha::Cut => 2,
                    },
                ),
            },
            picture,
            ramp,
            alpha: self.alpha,
            order: f32::from(self.level) * f32::from_bits(self.reach),
        }
    }
}
