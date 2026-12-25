//! The render world's side of [`PertUiGpuPresenter`].

use super::PertUiGpuPresenter;
use crate::{PertUiDiagnostics, PertUiFrame};
use bevy_app::SubApp;
use bevy_asset::{AssetId, Assets};
use bevy_ecs::{
    resource::Resource,
    schedule::IntoScheduleConfigs,
    system::{Res, ResMut},
};
use bevy_image::Image;
use bevy_platform::collections::HashMap;
use bevy_platform::sync::{Arc, Mutex, PoisonError};
use bevy_render::{
    ExtractSchedule, MainWorld, Render, RenderStartup, RenderSystems,
    render_asset::RenderAssets,
    render_resource::{CommandEncoderDescriptor, TextureFormat, TextureId},
    renderer::{RenderDevice, RenderQueue},
    texture::GpuImage,
};
use pert_ui_wgpu::v30::{RenderError, SceneRenderer, SceneShared, TargetLoad, TargetSpec};

const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

/// The pipelines of a device while they are built. That fails when the device
/// lacks something they need.
#[derive(Clone)]
pub(crate) struct Building(Arc<Mutex<Option<Result<SceneShared, RenderError>>>>);

impl Building {
    /// Finishes at once, except in a browser.
    pub(crate) fn start(device: &RenderDevice) -> Self {
        let device = device.wgpu_device().clone();
        #[cfg(not(target_arch = "wasm32"))]
        return Self(Arc::new(Mutex::new(Some(SceneShared::new(
            device,
            [FORMAT],
        )))));
        #[cfg(target_arch = "wasm32")]
        {
            let building = Self(Arc::new(Mutex::new(None)));
            let done = building.clone();
            bevy_tasks::IoTaskPool::get()
                .spawn_local(async move {
                    let result = SceneShared::new_async(device, [FORMAT]).await;
                    *done.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
                })
                .detach();
            building
        }
    }

    /// Takes the result, or returns `None` if there is none yet.
    pub(crate) fn take(&self) -> Option<Result<SceneShared, RenderError>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// The pipelines of the present device, built when first needed.
#[derive(Default)]
struct Shared {
    ready: Option<SceneShared>,
    building: Option<Building>,
}

impl Shared {
    /// Returns `None` while they are being built.
    fn get(&mut self, device: &RenderDevice) -> Result<Option<SceneShared>, RenderError> {
        if self.ready.is_none() {
            let building = self.building.get_or_insert_with(|| Building::start(device));
            if let Some(result) = building.take() {
                self.building = None;
                self.ready = Some(result?);
            }
        }
        Ok(self.ready.clone())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn renderer(shared: &SceneShared) -> Result<SceneRenderer, RenderError> {
    SceneRenderer::new(shared, FORMAT)
}

/// Needs no waiting, since `shared` already has the pipelines of the format.
#[cfg(target_arch = "wasm32")]
fn renderer(shared: &SceneShared) -> Result<SceneRenderer, RenderError> {
    use std::task::{Context, Poll, Waker};
    let creation = std::pin::pin!(SceneRenderer::new_async(shared, FORMAT));
    match creation.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(result) => result,
        Poll::Pending => Err(RenderError::Graphics(
            "the pipelines of the UI are missing".into(),
        )),
    }
}

/// The latest scene of an image, kept to draw it again in a new texture.
struct Scene {
    frame: PertUiFrame,
    renderer: Option<SceneRenderer>,
    /// The texture that `frame` was drawn in, or could not be drawn in.
    done: Option<TextureId>,
}

#[derive(Default, Resource)]
struct Scenes {
    shared: Shared,
    scenes: HashMap<AssetId<Image>, Scene>,
    /// Errors to report in the main world.
    errors: Vec<String>,
}

/// Adds the drawing of scenes to `render_app`.
pub(crate) fn add_scene_drawing(render_app: &mut SubApp) {
    render_app
        .init_resource::<Scenes>()
        .add_systems(RenderStartup, forget_device)
        .add_systems(ExtractSchedule, extract_scenes)
        .add_systems(Render, draw_scenes.in_set(RenderSystems::PrepareResources));
}

/// Drops what belongs to an earlier device. The scenes remain.
fn forget_device(mut scenes: ResMut<Scenes>) {
    scenes.shared = Shared::default();
    for scene in scenes.scenes.values_mut() {
        scene.renderer = None;
        scene.done = None;
    }
}

fn extract_scenes(mut main: ResMut<MainWorld>, mut scenes: ResMut<Scenes>) {
    let scenes = &mut *scenes;
    if let Some(mut diagnostics) = main.get_resource_mut::<PertUiDiagnostics>() {
        for error in scenes.errors.drain(..) {
            diagnostics.count(error);
        }
    }
    let Some(mut presenter) = main.get_resource_mut::<PertUiGpuPresenter>() else {
        return;
    };
    if let Some(shared) = presenter.shared.take() {
        scenes.shared.ready = Some(shared);
    }
    for (image, frame) in presenter.pending.drain(..) {
        let renderer = scenes
            .scenes
            .remove(&image)
            .and_then(|scene| scene.renderer);
        let scene = Scene {
            frame,
            renderer,
            done: None,
        };
        scenes.scenes.insert(image, scene);
    }
    if let Some(images) = main.get_resource::<Assets<Image>>() {
        scenes.scenes.retain(|image, _| images.contains(*image));
    }
}

fn draw_scenes(
    mut scenes: ResMut<Scenes>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Scenes {
        shared,
        scenes,
        errors,
    } = &mut *scenes;
    for (id, scene) in scenes {
        let Some(image) = images.get(*id) else {
            continue;
        };
        let texture = image.texture.id();
        if scene.done == Some(texture) {
            continue;
        }
        let result = match shared.get(&device) {
            Ok(None) => continue,
            Ok(Some(shared)) => draw(scene, image, &shared, &device, &queue),
            Err(error) => Err(error),
        };
        // Also when it failed: the same scene would only fail again.
        scene.done = Some(texture);
        if let Err(error) = result {
            let error = error.to_string();
            bevy_log::error!("pert-ui-bevy: {error}");
            errors.push(error);
        }
    }
}

fn draw(
    scene: &mut Scene,
    image: &GpuImage,
    shared: &SceneShared,
    device: &RenderDevice,
    queue: &RenderQueue,
) -> Result<(), RenderError> {
    let renderer = match &mut scene.renderer {
        Some(renderer) => renderer,
        None => scene.renderer.insert(renderer(shared)?),
    };
    renderer.prepare_arc(
        queue,
        scene.frame.scene().clone(),
        TargetSpec::full(scene.frame.extent()),
    )?;
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("pert_ui_scene"),
    });
    let encoded = renderer.encode(
        &mut encoder,
        &image.texture_view,
        TargetLoad::ClearPremultiplied,
    )?;
    // Submitted here, so that every camera sees the new pixels. A rejected
    // submission is an error of the device, which Bevy handles by replacing it or
    // by ending the app.
    queue.submit([encoder.finish()]);
    renderer.mark_submitted(encoded);
    Ok(())
}
