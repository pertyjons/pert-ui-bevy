//! Scene snapshot (`Send + Sync`) and Phase 1 CPU-to-Bevy-`Image` presenter.

use bevy_asset::Handle;
#[cfg(feature = "cpu")]
use bevy_asset::{Assets, RenderAssetUsages};
use bevy_ecs::resource::Resource;
use bevy_image::Image;
#[cfg(feature = "cpu")]
use bevy_render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use pert_ui_scene::{DisplayList, PhysicalExtent};
use std::sync::Arc;

/// Monotonic identity of a painted scene, produced only by [`crate::PertUiHost`].
///
/// The default value means that nothing has been painted yet.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FrameRevision(u64);

impl FrameRevision {
    /// Number of scenes painted up to and including this revision.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Revision following this one. A `u64` cannot realistically overflow here.
    pub(crate) const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl std::fmt::Display for FrameRevision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Immutable, `Send + Sync` scene snapshot extracted from [`crate::PertUiHost`].
///
/// The `revision` counter increments only when `pert-ui` actually paints a new
/// scene, allowing render backends (both Phase 1 CPU and Phase 3 GPU) to skip
/// work completely for unchanged HUD frames.
#[derive(Clone, Debug)]
pub struct PertUiFrame {
    revision: FrameRevision,
    scene: Arc<DisplayList>,
    extent: PhysicalExtent,
}

impl PertUiFrame {
    /// Creates a new frame snapshot.
    pub(crate) const fn new(
        revision: FrameRevision,
        scene: Arc<DisplayList>,
        extent: PhysicalExtent,
    ) -> Self {
        Self {
            revision,
            scene,
            extent,
        }
    }

    /// Monotonic revision produced by [`crate::PertUiHost`].
    #[must_use]
    pub const fn revision(&self) -> FrameRevision {
        self.revision
    }

    /// Shared immutable [`DisplayList`].
    #[must_use]
    pub fn scene(&self) -> &Arc<DisplayList> {
        &self.scene
    }

    /// Physical pixel extent of this frame.
    #[must_use]
    pub const fn extent(&self) -> PhysicalExtent {
        self.extent
    }
}

/// Latest painted frame stored in Bevy's `MainWorld` for extraction or CPU
/// rasterization.
#[derive(Clone, Debug, Default, Resource)]
pub struct PertUiLatestFrame {
    pub(crate) frame: Option<PertUiFrame>,
}

impl PertUiLatestFrame {
    /// Most recent painted frame, or `None` before the first nonzero paint.
    #[must_use]
    pub const fn frame(&self) -> Option<&PertUiFrame> {
        self.frame.as_ref()
    }
}

/// Bevy [`Image`] handle holding the rasterized premultiplied sRGB UI texture
/// produced in Phase 1 (and shared with the Phase 3 GPU cached-texture path).
///
/// Texture format is [`TextureFormat::Rgba8UnormSrgb`]. Pixels hold
/// sRGB-encoded **premultiplied** linear RGB with linear alpha, so any final
/// composite over a Bevy view must use premultiplied alpha blending.
#[derive(Clone, Debug, Default, Resource)]
pub struct PertUiTexture {
    image: Option<Handle<Image>>,
    uploaded_revision: FrameRevision,
}

impl PertUiTexture {
    /// Handle to the cached `Rgba8UnormSrgb` UI texture, once allocated.
    #[must_use]
    pub const fn image(&self) -> Option<&Handle<Image>> {
        self.image.as_ref()
    }

    /// Revision last uploaded to [`Self::image`], or
    /// [`FrameRevision::default`] before the first upload.
    #[must_use]
    pub const fn uploaded_revision(&self) -> FrameRevision {
        self.uploaded_revision
    }
}

/// Main-thread (`NonSend`) Phase 1 software rasterizer uploading damaged
/// [`PertUiFrame`] snapshots into [`PertUiTexture`].
#[cfg(feature = "cpu")]
pub struct PertUiCpuPresenter {
    renderer: pert_ui::cpu::CpuRenderer,
}

#[cfg(feature = "cpu")]
impl std::fmt::Debug for PertUiCpuPresenter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PertUiCpuPresenter").finish_non_exhaustive()
    }
}

#[cfg(feature = "cpu")]
impl Default for PertUiCpuPresenter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "cpu")]
impl PertUiCpuPresenter {
    /// Creates a new CPU presenter with retained vector/gradient caches.
    #[must_use]
    pub fn new() -> Self {
        Self {
            renderer: pert_ui::cpu::CpuRenderer::new(),
        }
    }

    /// Rasterizes `frame` into `texture` inside `images` if its revision is
    /// newer than [`PertUiTexture::uploaded_revision`].
    ///
    /// Returns `Ok(true)` if the texture was updated, or `Ok(false)` if it was
    /// already up to date.
    ///
    /// Revisions are only comparable within one [`crate::PertUiHost`], so use a
    /// new [`PertUiTexture`] for another host.
    ///
    /// # Errors
    /// Returns [`crate::PertUiBevyError::CpuRender`] if `CpuRenderer::render`
    /// refuses the scene (for example due to an empty viewport or size limit).
    pub fn sync_frame(
        &mut self,
        frame: &PertUiFrame,
        texture: &mut PertUiTexture,
        images: &mut Assets<Image>,
    ) -> Result<bool, crate::PertUiBevyError> {
        if frame.revision() <= texture.uploaded_revision && texture.image.is_some() {
            return Ok(false);
        }
        let rendered = self.renderer.render(frame.scene())?;
        let size = Extent3d {
            width: rendered.width(),
            height: rendered.height(),
            depth_or_array_layers: 1,
        };
        let mut bytes = Some(rendered.pixels().to_vec());
        if let Some(handle) = &texture.image
            && let Some(mut existing) = images.get_mut(handle)
        {
            if existing.texture_descriptor.size == size
                && existing.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb
            {
                existing.data = bytes.take();
            } else if let Some(data) = bytes.take() {
                *existing = Image::new(
                    size,
                    TextureDimension::D2,
                    data,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
            }
        }
        if let Some(data) = bytes {
            let image = Image::new(
                size,
                TextureDimension::D2,
                data,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            );
            texture.image = Some(images.add(image));
        }
        texture.uploaded_revision = frame.revision();
        Ok(true)
    }
}
