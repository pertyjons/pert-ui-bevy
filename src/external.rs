//! Host-owned images referenced by external draw commands.

use crate::PertUiBevyError;
use bevy_asset::{AssetId, Handle};
use bevy_ecs::resource::Resource;
use bevy_image::Image;
use bevy_platform::collections::HashMap;
use pert_ui::ExternalTextureId;

/// When to redraw a UI scene sampling a Bevy image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextureUpdate {
    /// Redraw on a new scene, replacement GPU texture or explicit
    /// [invalidation](PertUiExternalTextures::mark_dirty).
    #[default]
    OnRequest,
    /// Also redraw on every rendered frame while the image is available.
    /// The application drives the event loop and the camera.
    EveryFrame,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ContentRevision(u64);

#[derive(Debug)]
struct Entry {
    image: Handle<Image>,
    update: TextureUpdate,
    revision: ContentRevision,
}

/// Bevy images that components can draw with `Painter::draw_external_texture`.
///
/// The plugin inserts this resource before startup. Keep it for the life of
/// the app. IDs are local to this registry and never reused within it.
/// Registration retains the handle until removal or replacement.
///
/// Use single-layer, single-sampled, filterable 2D color textures with
/// `TEXTURE_BINDING` and a sampleable 2D view (typically sRGB). Use opaque alpha for a
/// camera with undefined alpha. Do not feed a scene's output back into itself,
/// including through a camera. Scenes using external images are rendered
/// after all cameras and before the window overlay. Chaining such scenes
/// is unsupported because their relative draw order is unspecified.
///
/// Missing images or an absent registry use the CPU presenter's substitute,
/// transparent black (black with opaque sampling). After a GPU encode error
/// the scene waits for a new frame, target, binding or explicit
/// [invalidation](Self::mark_dirty) before retrying, even in live mode.
#[derive(Debug, Default, Resource)]
pub struct PertUiExternalTextures {
    last: u64,
    entries: HashMap<ExternalTextureId, Entry>,
}

impl PertUiExternalTextures {
    /// Registers an image. The asset may still be loading.
    ///
    /// # Errors
    /// Returns an error if all nonzero IDs have been issued.
    pub fn register(
        &mut self,
        image: Handle<Image>,
        update: TextureUpdate,
    ) -> Result<ExternalTextureId, PertUiBevyError> {
        let id = self
            .last
            .checked_add(1)
            .and_then(ExternalTextureId::from_raw)
            .ok_or(PertUiBevyError::TextureIdsExhausted)?;
        self.last = id.get().get();
        self.entries.insert(
            id,
            Entry {
                image,
                update,
                revision: ContentRevision::default(),
            },
        );
        Ok(id)
    }

    /// Changes the image behind an ID, preserving its update policy.
    ///
    /// # Errors
    /// Returns an error for an unknown or removed ID.
    pub fn replace(
        &mut self,
        id: ExternalTextureId,
        image: Handle<Image>,
    ) -> Result<(), PertUiBevyError> {
        self.entry(id)?.image = image;
        Ok(())
    }

    /// Changes the refresh policy without replacing the image or ID.
    ///
    /// # Errors
    /// Returns an error for an unknown or removed ID.
    pub fn set_update(
        &mut self,
        id: ExternalTextureId,
        update: TextureUpdate,
    ) -> Result<(), PertUiBevyError> {
        self.entry(id)?.update = update;
        Ok(())
    }

    /// Requests a redraw on the next render for pixels changed in place.
    /// This does not wake the application or invalidate UI layout or paint.
    ///
    /// # Errors
    /// Returns an error for an unknown ID or an exhausted revision counter.
    pub fn mark_dirty(&mut self, id: ExternalTextureId) -> Result<(), PertUiBevyError> {
        let revision = &mut self.entry(id)?.revision;
        revision.0 = revision
            .0
            .checked_add(1)
            .ok_or(PertUiBevyError::TextureRevisionExhausted(id))?;
        Ok(())
    }

    /// Releases the handle. References still in a scene use the missing image.
    ///
    /// # Errors
    /// Returns an error for an unknown or already removed ID.
    pub fn unregister(&mut self, id: ExternalTextureId) -> Result<(), PertUiBevyError> {
        self.entries
            .remove(&id)
            .map(drop)
            .ok_or(PertUiBevyError::UnknownTexture(id))
    }

    fn entry(&mut self, id: ExternalTextureId) -> Result<&mut Entry, PertUiBevyError> {
        self.entries
            .get_mut(&id)
            .ok_or(PertUiBevyError::UnknownTexture(id))
    }

    /// The registered image and refresh policy, if present.
    #[must_use]
    pub fn get(&self, id: ExternalTextureId) -> Option<(AssetId<Image>, TextureUpdate)> {
        self.entries
            .get(&id)
            .map(|entry| (entry.image.id(), entry.update))
    }

    /// The registered image, if present.
    #[must_use]
    pub fn image(&self, id: ExternalTextureId) -> Option<&Handle<Image>> {
        self.entries.get(&id).map(|entry| &entry.image)
    }

    #[cfg(all(
        feature = "gpu",
        any(
            target_os = "linux",
            target_os = "macos",
            target_os = "windows",
            target_arch = "wasm32"
        )
    ))]
    pub(crate) fn extract(&self, target: &mut HashMap<ExternalTextureId, Source>) {
        target.clear();
        target.extend(self.entries.iter().map(|(&id, entry)| {
            (
                id,
                Source {
                    image: entry.image.id(),
                    update: entry.update,
                    revision: entry.revision,
                },
            )
        }));
    }
}

#[cfg(all(
    feature = "gpu",
    any(
        target_os = "linux",
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32"
    )
))]
#[derive(Clone, Copy)]
pub(crate) struct Source {
    pub(crate) image: AssetId<Image>,
    pub(crate) update: TextureUpdate,
    pub(crate) revision: ContentRevision,
}
