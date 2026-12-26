//! Final composite of [`PertUiTexture`] over the primary window.
//!
//! The pass runs once per frame after every camera, so the UI is not tonemapped,
//! multisampled or drawn again for each camera. It writes to the output a camera
//! already targets, which is also what Bevy's screenshots read.

use crate::PertUiTexture;
use bevy_app::SubApp;
use bevy_asset::AssetId;
use bevy_camera::NormalizedRenderTarget;
use bevy_core_pipeline::{
    blit::{BlitPipeline, BlitPipelineKey},
    schedule::camera_driver,
};
use bevy_ecs::{
    entity::{ContainsEntity, Entity},
    query::With,
    resource::Resource,
    schedule::IntoScheduleConfigs,
    system::{Local, Query, Res, ResMut},
};
use bevy_image::Image;
use bevy_render::{
    Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderSystems,
    camera::ExtractedCamera,
    render_asset::RenderAssets,
    render_resource::{
        BindGroup, BlendState, CachedRenderPipelineId, CommandEncoderDescriptor, PipelineCache,
        RenderPassDescriptor, SpecializedRenderPipelines, TextureViewId,
    },
    renderer::{PendingCommandBuffers, RenderDevice, RenderGraph, RenderGraphSystems},
    sync_world::MainEntity,
    texture::GpuImage,
    view::ViewTarget,
};
use bevy_window::PrimaryWindow;

/// Texture to composite this frame, extracted from the main world.
#[derive(Debug, Default, Resource)]
struct ExtractedUiTexture(Option<AssetId<Image>>);

/// Pipeline for the current output format. Reset with the render device.
#[derive(Default, Resource)]
struct CompositePipeline(Option<(CachedRenderPipelineId, BlitPipelineKey)>);

/// Wakes a reactive event loop while the composite waits for GPU resources.
#[cfg(feature = "winit")]
#[derive(Resource)]
struct RenderWake(bevy_winit::EventLoopProxy<bevy_winit::WinitUserEvent>);

/// Most consecutive frames requested while waiting for GPU resources, about two
/// seconds at 60 Hz. After that something has failed for good, and the pass only
/// tries again when the app updates for another reason.
#[cfg(feature = "winit")]
const MAX_WAITING_WAKES: u32 = 120;

/// Adds the composite pass to `render_app`.
pub(crate) fn add_composite_pass(render_app: &mut SubApp) {
    render_app
        .init_resource::<ExtractedUiTexture>()
        .init_gpu_resource::<CompositePipeline>()
        .add_systems(ExtractSchedule, extract_ui_texture)
        .add_systems(
            Render,
            // The pipeline cache uses interior mutability; Bevy's own prepare
            // systems for blits ignore the same ambiguities.
            prepare_composite_pipeline
                .in_set(RenderSystems::Prepare)
                .ambiguous_with_all(),
        )
        .add_systems(
            RenderGraph,
            composite_ui
                .in_set(RenderGraphSystems::Render)
                .after(crate::DrawExternalScenes)
                .after(camera_driver),
        );
}

/// Lets the composite pass wake the event loop behind `proxy`.
#[cfg(feature = "winit")]
pub(crate) fn set_render_wake(
    render_app: &mut SubApp,
    proxy: bevy_winit::EventLoopProxy<bevy_winit::WinitUserEvent>,
) {
    render_app.insert_resource(RenderWake(proxy));
}

fn extract_ui_texture(
    texture: Extract<Res<PertUiTexture>>,
    mut extracted: ResMut<ExtractedUiTexture>,
) {
    extracted.0 = texture.image().map(bevy_asset::Handle::id);
}

/// First camera output that belongs to the primary window.
///
/// Cameras sharing a window also share its output, so any of them will do.
fn primary_output<'a>(
    primary: &Query<MainEntity, With<PrimaryWindow>>,
    views: &'a Query<(&ExtractedCamera, &ViewTarget)>,
) -> Option<&'a ViewTarget> {
    let primary: Entity = primary.iter().next()?;
    views.iter().find_map(|(camera, target)| {
        let on_primary = matches!(
            &camera.target,
            Some(NormalizedRenderTarget::Window(window)) if window.entity() == primary
        );
        (on_primary && target.out_texture().is_some()).then_some(target)
    })
}

fn prepare_composite_pipeline(
    mut composite: ResMut<CompositePipeline>,
    mut pipeline_cache: ResMut<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<BlitPipeline>>,
    blit: Res<BlitPipeline>,
    primary: Query<MainEntity, With<PrimaryWindow>>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
) {
    let Some(target_format) =
        primary_output(&primary, &views).and_then(ViewTarget::out_texture_view_format)
    else {
        return;
    };
    let key = BlitPipelineKey {
        target_format,
        // The texture is premultiplied; straight alpha would darken its edges.
        blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        samples: 1,
        source_space: None,
    };
    if composite.0.is_some_and(|(_, current)| current == key) {
        return;
    }
    let id = pipelines.specialize(&pipeline_cache, &blit, key);
    // Avoid a visible frame without UI when the format changes.
    pipeline_cache.block_on_render_pipeline(id);
    composite.0 = Some((id, key));
}

#[expect(
    clippy::too_many_arguments,
    reason = "each parameter is a separate Bevy resource or query"
)]
fn composite_ui(
    texture: Res<ExtractedUiTexture>,
    images: Res<RenderAssets<GpuImage>>,
    composite: Res<CompositePipeline>,
    pipeline_cache: Res<PipelineCache>,
    blit: Res<BlitPipeline>,
    device: Res<RenderDevice>,
    mut pending: ResMut<PendingCommandBuffers>,
    primary: Query<MainEntity, With<PrimaryWindow>>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
    mut cached: Local<Option<(TextureViewId, BindGroup)>>,
    #[cfg(feature = "winit")] wake: Option<Res<RenderWake>>,
    #[cfg(feature = "winit")] mut waited: Local<u32>,
) {
    let Some(image) = texture.0 else {
        return;
    };
    // Load the camera's pixels instead of clearing them.
    let Some(attachment) =
        primary_output(&primary, &views).and_then(|view| view.out_texture_color_attachment(None))
    else {
        return;
    };
    let ready = images.get(image).zip(
        composite
            .0
            .and_then(|(id, _)| pipeline_cache.get_render_pipeline(id)),
    );
    let Some((image, pipeline)) = ready else {
        // Shaders load asynchronously. An idle reactive app would otherwise not
        // update again, and the UI would stay invisible until the next event.
        #[cfg(feature = "winit")]
        if let Some(wake) = wake
            && *waited < MAX_WAITING_WAKES
        {
            *waited += 1;
            if let Err(err) = wake.0.send_event(bevy_winit::WinitUserEvent::WakeUp) {
                bevy_log::debug!("pert-ui-bevy: the event loop has closed: {err}");
            }
            if *waited == MAX_WAITING_WAKES {
                bevy_log::error!("pert-ui-bevy: the UI texture or its pipeline is not ready");
            }
        }
        return;
    };
    #[cfg(feature = "winit")]
    {
        *waited = 0;
    }

    let view_id = image.texture_view.id();
    if cached.as_ref().is_none_or(|(id, _)| *id != view_id) {
        *cached = Some((
            view_id,
            blit.create_bind_group(&device, &image.texture_view, &pipeline_cache),
        ));
    }
    let Some((_, bind_group)) = cached.as_ref() else {
        return;
    };

    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("pert_ui_composite"),
    });
    {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("pert_ui_composite"),
            color_attachments: &[Some(attachment)],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    pending.push_encoder(encoder, "pert_ui_composite");
}
