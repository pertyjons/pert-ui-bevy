//! Shadows with the color of a light, as coverage.

use crate::{SolidError, stack::Area};
use pert_ui_scene::{
    Color, DisplayList, DrawCommand, FrameMapping, MaskBlend, MaskImage, PreparedShadow,
    QuarterTurn, Rect, Shadow, ShadowCaster, VectorGeometry, VectorRasterizer, Viewport,
};

/// What a glow comes from, when that is not a box.
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Mask(&'a MaskImage),
    Vector(&'a VectorGeometry),
}

/// All that decides a glow except its color.
pub(crate) struct Glow<'a> {
    pub(crate) caster: ShadowCaster,
    pub(crate) shadow: Shadow,
    pub(crate) clip: Option<Rect>,
    pub(crate) viewport: Viewport,
    pub(crate) source: Option<Source<'a>>,
}

/// A [`Glow`] that outlives its scene.
pub(crate) struct KeptGlow {
    /// The mask or vector in it means nothing in another scene.
    caster: ShadowCaster,
    shadow: Shadow,
    clip: Option<Rect>,
    viewport: Viewport,
    mask: Option<MaskImage>,
    vector: Option<VectorGeometry>,
}

/// The caster with the place that `source` has in a scene of its own.
fn alone(caster: ShadowCaster, source: Option<Source>, scene: &mut DisplayList) -> ShadowCaster {
    match (caster, source) {
        (ShadowCaster::Mask { rect, turn, .. }, Some(Source::Mask(mask))) => {
            ShadowCaster::mask(rect, scene.intern_mask(mask), turn)
        }
        (ShadowCaster::Vector { origin, scale, .. }, Some(Source::Vector(vector))) => {
            ShadowCaster::vector(scene.intern_vector(vector), origin, scale)
        }
        _ => caster,
    }
}

impl Glow<'_> {
    fn scene(&self) -> (DisplayList, ShadowCaster) {
        let mut scene = DisplayList::new(self.viewport, Color::WHITE);
        let caster = alone(self.caster, self.source, &mut scene);
        (scene, caster)
    }

    pub(crate) fn keep(&self) -> KeptGlow {
        let (mask, vector) = match self.source {
            Some(Source::Mask(mask)) => (Some(mask.clone()), None),
            Some(Source::Vector(vector)) => (None, Some(vector.clone())),
            None => (None, None),
        };
        KeptGlow {
            caster: self.scene().1,
            shadow: self.shadow,
            clip: self.clip,
            viewport: self.viewport,
            mask,
            vector,
        }
    }

    /// Where it shines and how much, as the renderers of `pert-ui` have it.
    pub(crate) fn cover(&self) -> Result<Option<Covered>, SolidError> {
        match self.caster {
            ShadowCaster::Shape { rect, shape, .. } => self.cover_box(|mapping| {
                PreparedShadow::new(rect, shape, self.shadow, self.clip, mapping)
            }),
            ShadowCaster::InnerShape { rect, shape, .. } => self.cover_box(|mapping| {
                PreparedShadow::inner(rect, shape, self.shadow, self.clip, mapping)
            }),
            _ => {
                let (mut scene, caster) = self.scene();
                let shadow = self.shadow;
                scene.push(DrawCommand::draw_shadow(
                    caster,
                    shadow,
                    Color::WHITE,
                    self.clip,
                ));
                cover(&scene)
            }
        }
    }

    fn cover_box(
        &self,
        prepare: impl FnOnce(
            &FrameMapping,
        )
            -> Result<Option<PreparedShadow>, pert_ui_scene::ShapePrepareError>,
    ) -> Result<Option<Covered>, SolidError> {
        let frame = self.viewport.frame_extent();
        let mapping = FrameMapping::new(frame.width(), frame.height(), self.viewport)?;
        let Some(prepared) = prepare(&mapping)? else {
            return Ok(None);
        };
        let [left, top, right, bottom] = prepared.span();
        let (width, height) = (right - left, bottom - top);
        let places = (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y)));
        let pixels = places.map(|(x, y)| (prepared.coverage(x, y) * 255.0).round() as u8);
        let mask = MaskImage::new(width, height, pixels.collect())?;
        let across = self.viewport.width() / frame.width() as f32;
        let down = self.viewport.height() / frame.height() as f32;
        let area = [
            left as f32 * across,
            top as f32 * down,
            width as f32 * across,
            height as f32 * down,
        ];
        Ok(Some(Covered {
            area,
            mask,
            blend: MaskBlend::Linear,
            turn: QuarterTurn::None,
        }))
    }
}

impl KeptGlow {
    /// Whether it is `glow` from an earlier scene.
    pub(crate) fn is(&self, glow: &Glow) -> bool {
        let same_source = match glow.source {
            Some(Source::Mask(mask)) => self.mask.as_ref() == Some(mask),
            Some(Source::Vector(vector)) => self.vector.as_ref() == Some(vector),
            None => self.mask.is_none() && self.vector.is_none(),
        };
        same_source
            && self.shadow == glow.shadow
            && self.clip == glow.clip
            && self.viewport == glow.viewport
            && self.caster == glow.scene().1
    }
}

/// Coverage, and how it is meant.
#[derive(Clone)]
pub(crate) struct Covered {
    pub(crate) area: Area,
    pub(crate) mask: MaskImage,
    pub(crate) blend: MaskBlend,
    pub(crate) turn: QuarterTurn,
}

/// The coverage of the only command in `scene`, or `None` if nothing of it shows.
pub(crate) fn cover(scene: &DisplayList) -> Result<Option<Covered>, SolidError> {
    let covered = VectorRasterizer::default().prepare(scene)?;
    let [
        DrawCommand::DrawMask {
            rect,
            mask,
            blend,
            turn,
            ..
        },
    ] = covered.commands()
    else {
        return Ok(None);
    };
    Ok(covered.mask(*mask).map(|mask| Covered {
        area: rect.values(),
        mask: mask.clone(),
        blend: *blend,
        turn: *turn,
    }))
}
