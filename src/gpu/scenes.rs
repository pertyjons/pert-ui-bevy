//! The render world's side of [`PertUiGpuPresenter`].

use super::PertUiGpuPresenter;
use crate::{
    PertUiDiagnostics, PertUiExternalTextures, PertUiFrame, TextureUpdate,
    external::{ContentRevision, Source},
};
use bevy_app::SubApp;
use bevy_asset::{AssetId, Assets};
use bevy_core_pipeline::schedule::camera_driver;
use bevy_ecs::{
    change_detection::DetectChanges,
    resource::Resource,
    schedule::IntoScheduleConfigs,
    system::{Res, ResMut},
};
use bevy_image::Image;
use bevy_platform::collections::HashMap;
use bevy_platform::sync::{Arc, Mutex, PoisonError};
use bevy_render::{
    Extract, ExtractSchedule, MainWorld, Render, RenderStartup, RenderSystems,
    render_asset::RenderAssets,
    render_resource::{
        CommandEncoderDescriptor, TextureFormat, TextureId, TextureUsages, TextureViewDimension,
        TextureViewId,
    },
    renderer::{PendingCommandBuffers, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue},
    texture::{FallbackImageZero, GpuImage},
};
use pert_ui::ExternalTextureId;
use pert_ui_wgpu::v30::{
    EncodedFrame, ExternalTextureBinding, RenderError, SceneRenderer, SceneShared, TargetLoad,
    TargetSpec,
};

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
    bindings: HashMap<ExternalTextureId, Bound>,
    late: LatePass,
    submitted: Option<EncodedFrame>,
    /// The texture that `frame` was drawn in, or could not be drawn in.
    done: Option<TextureId>,
}

/// A failed encode needs a changed input before it is worth retrying.
/// Keep the bindings so a source change or mark_dirty can trigger recovery.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LatePass {
    Idle,
    Scheduled,
    Failed,
}

#[derive(Clone, Copy)]
struct Bound {
    texture: TextureId,
    view: TextureViewId,
    revision: ContentRevision,
    available: bool,
}

#[derive(Default, Resource)]
struct Sources(HashMap<ExternalTextureId, Source>);

#[derive(Default, Resource)]
struct Scenes {
    hidden_primary: Option<AssetId<Image>>,
    shared: Shared,
    scenes: HashMap<AssetId<Image>, Scene>,
    /// Errors to report in the main world.
    errors: Vec<String>,
}

/// Adds the drawing of scenes to `render_app`.
pub(crate) fn add_scene_drawing(render_app: &mut SubApp) {
    render_app
        .init_resource::<Scenes>()
        .init_resource::<Sources>()
        .add_systems(ExtractSchedule, extract_sources)
        .add_systems(
            RenderGraph,
            (
                draw_external
                    .in_set(crate::DrawExternalScenes)
                    .in_set(RenderGraphSystems::Render)
                    .after(camera_driver),
                mark_submitted.in_set(RenderGraphSystems::Finish),
            ),
        )
        .add_systems(RenderStartup, forget_device)
        .add_systems(ExtractSchedule, extract_scenes)
        .add_systems(Render, draw_scenes.in_set(RenderSystems::PrepareResources));
}

/// Drops what belongs to an earlier device. The scenes remain.
fn forget_device(mut scenes: ResMut<Scenes>) {
    scenes.shared = Shared::default();
    for scene in scenes.scenes.values_mut() {
        scene.renderer = None;
        scene.bindings.clear();
        scene.late = LatePass::Idle;
        scene.submitted = None;
        scene.done = None;
    }
}

fn extract_sources(
    registry: Extract<Option<Res<PertUiExternalTextures>>>,
    mut sources: ResMut<Sources>,
) {
    match registry.as_ref() {
        Some(registry) if registry.is_changed() => registry.extract(&mut sources.0),
        Some(_) => {}
        None => sources.0.clear(),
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
    scenes.hidden_primary = presenter.hidden_primary;
    if let Some(shared) = presenter.shared.take() {
        scenes.shared.ready = Some(shared);
    }
    for (image, frame) in presenter.pending.drain(..) {
        let mut scene = scenes.scenes.remove(&image).unwrap_or_else(|| Scene {
            frame: frame.clone(),
            renderer: None,
            bindings: HashMap::default(),
            done: None,
            late: LatePass::Idle,
            submitted: None,
        });
        scene.frame = frame;
        scene.done = None;
        scenes.scenes.insert(image, scene);
    }
    if let Some(images) = main.get_resource::<Assets<Image>>() {
        scenes.scenes.retain(|image, _| images.contains(*image));
    }
}

fn draw_scenes(
    mut scenes: ResMut<Scenes>,
    images: Res<RenderAssets<GpuImage>>,
    sources: Res<Sources>,
    fallback: Res<FallbackImageZero>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    let Scenes {
        shared,
        scenes,
        errors,
        hidden_primary,
    } = &mut *scenes;
    for (id, scene) in scenes {
        if hidden_primary.as_ref() == Some(id) {
            continue;
        }
        let Some(image) = images.get(*id) else {
            continue;
        };
        let texture = image.texture.id();
        let changed = scene.done != Some(texture);
        if !changed && scene.bindings.is_empty() {
            continue;
        }
        let result = if changed {
            scene.late = LatePass::Idle;
            match shared.get(&device) {
                Ok(None) => continue,
                Ok(Some(shared)) => prepare(scene, image, &shared, &device, &queue),
                Err(error) => Err(error),
            }
        } else {
            Ok(())
        };
        scene.done = Some(texture);
        if let Err(error) = result {
            scene.bindings.clear();
            scene.renderer = None;
            report(errors, error);
            continue;
        }
        let Some(renderer) = &mut scene.renderer else {
            continue;
        };
        if renderer.referenced_external_textures().is_empty() {
            continue;
        }
        let mut refresh = changed;
        let mut live = false;
        // Only copy IDs when a view must be rebound. An unchanged live
        // source only needs another encode, even if its pixels changed.
        let mut changes = Vec::new();
        for &id in renderer.referenced_external_textures() {
            let source = sources.0.get(&id);
            let input = source.and_then(|s| images.get(s.image));
            let revision = source.map(|s| s.revision).unwrap_or_default();
            let input = input.unwrap_or(&fallback);
            let key = input.texture.id();
            if let Some(bound) = scene.bindings.get_mut(&id)
                && bound.texture == key
                && bound.view == input.texture_view.id()
            {
                refresh |= bound.revision != revision;
                live |= bound.available
                    && source.is_some_and(|s| s.update == TextureUpdate::EveryFrame);
                bound.revision = revision;
                continue;
            }
            changes.push((id, input, key, revision));
        }
        for (id, input, key, revision) in changes {
            let mut available = key != fallback.texture.id();
            if let Err(error) = bind(renderer, id, input, texture) {
                report(errors, error);
                available = false;
                if let Err(error) = bind(renderer, id, &fallback, texture) {
                    report(errors, error);
                    renderer.remove_external_texture(id);
                }
            }
            scene.bindings.insert(
                id,
                Bound {
                    texture: key,
                    view: input.texture_view.id(),
                    revision,
                    available,
                },
            );
            refresh = true;
        }
        if refresh || (live && scene.late != LatePass::Failed) {
            scene.late = LatePass::Scheduled;
        }
    }
}

fn report(errors: &mut Vec<String>, error: RenderError) {
    bevy_log::error!("pert-ui-bevy: {error}");
    errors.push(error.to_string());
}

fn bind(
    renderer: &mut SceneRenderer,
    id: ExternalTextureId,
    image: &GpuImage,
    target: TextureId,
) -> Result<(), RenderError> {
    let texture = &image.texture;
    if texture.id() == target || texture.depth_or_array_layers() != 1 {
        return Err(RenderError::UnsupportedGraphics(format!(
            "external texture {id:?} must be a single layer distinct from its output"
        )));
    }
    // The wgpu binding validates the underlying texture. Only Bevy knows
    // whether the view itself narrowed the usage or changed dimension.
    if image.texture_view_descriptor.as_ref().is_some_and(|view| {
        view.dimension
            .is_some_and(|d| d != TextureViewDimension::D2)
            || view
                .usage
                .is_some_and(|usage| !usage.contains(TextureUsages::TEXTURE_BINDING))
    }) {
        return Err(RenderError::UnsupportedGraphics(format!(
            "external texture {id:?} needs a sampleable 2D view"
        )));
    }
    renderer.set_external_texture(id, ExternalTextureBinding::new(&image.texture_view)?)
}

fn prepare(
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
    scene.bindings.retain(|id, _| {
        let used = renderer.referenced_external_textures().contains(id);
        if !used {
            renderer.remove_external_texture(*id);
        }
        used
    });
    if !renderer.referenced_external_textures().is_empty() {
        return Ok(());
    }

    // Ordinary scenes can be sampled by camera materials in this frame.
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("pert_ui_scene"),
    });
    let encoded = renderer.encode(
        &mut encoder,
        &image.texture_view,
        TargetLoad::ClearPremultiplied,
    )?;
    queue.submit([encoder.finish()]);
    renderer.mark_submitted(encoded);
    Ok(())
}

fn draw_external(
    mut scenes: ResMut<Scenes>,
    images: Res<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    mut pending: ResMut<PendingCommandBuffers>,
) {
    let Scenes {
        scenes,
        errors,
        hidden_primary,
        ..
    } = &mut *scenes;
    for (id, scene) in scenes {
        if hidden_primary.as_ref() == Some(id) || scene.late != LatePass::Scheduled {
            continue;
        }
        let (Some(renderer), Some(image)) = (&scene.renderer, images.get(*id)) else {
            continue;
        };
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("pert_ui_external"),
        });
        match renderer.encode(
            &mut encoder,
            &image.texture_view,
            TargetLoad::ClearPremultiplied,
        ) {
            Ok(token) => {
                // A direct submit here would precede the camera's pending commands.
                pending.push_encoder(encoder, "pert_ui_external");
                scene.late = LatePass::Idle;
                scene.submitted = Some(token);
            }
            Err(error) => {
                scene.late = LatePass::Failed;
                report(errors, error);
            }
        }
    }
}

fn mark_submitted(mut scenes: ResMut<Scenes>) {
    for scene in scenes.scenes.values_mut() {
        if let (Some(renderer), Some(token)) = (&mut scene.renderer, scene.submitted.take()) {
            renderer.mark_submitted(token);
        }
    }
}
