//! Hands painted scenes to the render world, which draws them on the GPU.

#[cfg(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_arch = "wasm32"
))]
pub(crate) mod scenes;

use crate::{PertUiFrame, PertUiTexture};
use bevy_asset::{AssetId, Assets, RenderAssetUsages};
use bevy_ecs::resource::Resource;
use bevy_image::Image;
use bevy_render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

/// Draws [`PertUiFrame`] snapshots into [`PertUiTexture`]s on the GPU.
///
/// [`crate::PertUiPlugin`] inserts this resource before `Startup`, or in a browser
/// some updates later, since WebGPU starts asynchronously. It does so only when it draws with the GPU: see [`crate::UiRenderer::Automatic`]. Use
/// `Option<ResMut<PertUiGpuPresenter>>`, with `PertUiCpuPresenter` as the
/// fallback. One presenter serves any number of hosts and textures.
///
/// Ordinary scenes draw before the cameras on a new frame or recreated
/// target. Scenes referencing [external images](crate::PertUiExternalTextures)
/// draw after the cameras and can refresh without a new UI frame.
/// The render world reports errors in
/// [`crate::PertUiDiagnostics`].
#[derive(Debug, Default, Resource)]
pub struct PertUiGpuPresenter {
    /// Only the primary window's UI follows its visibility. Other hosts
    /// control when to submit their own frames.
    pub(crate) hidden_primary: Option<AssetId<Image>>,
    /// Scenes the render world has not taken yet, at most one for each image.
    pending: Vec<(AssetId<Image>, PertUiFrame)>,
    /// Pipelines built while choosing the renderer, for the render world to take.
    #[cfg(any(
        target_os = "linux",
        target_os = "windows",
        target_os = "macos",
        target_arch = "wasm32"
    ))]
    shared: Option<pert_ui_wgpu::v30::SceneShared>,
}

impl PertUiGpuPresenter {
    #[cfg(all(
        feature = "gpu",
        any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos",
            target_arch = "wasm32"
        )
    ))]
    pub(crate) fn new(shared: pert_ui_wgpu::v30::SceneShared) -> Self {
        Self {
            shared: Some(shared),
            ..Self::default()
        }
    }

    /// Sends `frame` to be drawn into `texture` if its revision is newer than
    /// [`PertUiTexture::uploaded_revision`].
    ///
    /// Also sends the current revision when taking over from the CPU.
    /// Returns `true` if it was sent. Call it before `AssetEventSystems` in
    /// `PostUpdate` for the scene to be drawn in the same update. The image has
    /// no pixels in the main world.
    ///
    /// The image asset changes only when it is created or resized. Materials
    /// that use it need no update when only its content has changed.
    ///
    /// Revisions are only comparable within one [`crate::PertUiHost`], so use a
    /// new [`PertUiTexture`] for another host.
    pub fn sync_frame(
        &mut self,
        frame: &PertUiFrame,
        texture: &mut PertUiTexture,
        images: &mut Assets<Image>,
    ) -> bool {
        // A browser can finish GPU startup after the CPU has already
        // uploaded this revision. Send it once to the new presenter.
        if texture.is_current(frame, crate::render::Presenter::Gpu) {
            return false;
        }
        let size = Extent3d {
            width: frame.extent().width(),
            height: frame.extent().height(),
            depth_or_array_layers: 1,
        };
        let existing = texture.image().map(bevy_asset::Handle::id);
        let id = match existing.filter(|id| images.get(*id).is_some_and(|image| fits(image, size)))
        {
            Some(id) => id,
            None => texture.replace_image(target(size), images),
        };
        self.pending.retain(|(other, _)| *other != id);
        self.pending.push((id, frame.clone()));
        texture.set_uploaded(frame, crate::render::Presenter::Gpu);
        true
    }
}

const USAGE: TextureUsages = TextureUsages::RENDER_ATTACHMENT
    .union(TextureUsages::TEXTURE_BINDING)
    .union(TextureUsages::COPY_SRC)
    .union(TextureUsages::COPY_DST);

fn fits(image: &Image, size: Extent3d) -> bool {
    let texture = &image.texture_descriptor;
    image.data.is_none()
        && texture.size == size
        && texture.format == TextureFormat::Rgba8UnormSrgb
        && texture.usage.contains(USAGE)
}

fn target(size: Extent3d) -> Image {
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = USAGE;
    image
}
