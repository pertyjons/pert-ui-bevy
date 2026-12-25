use crate::{BackgroundPolicy, PertUiHost, map_cursor_icon};
#[cfg(feature = "cpu")]
use crate::{PertUiConfig, PertUiDiagnostics, PertUiLatestFrame, PertUiPlugin, PertUiTexture};
#[cfg(feature = "cpu")]
use bevy_app::{App, AppExit};
#[cfg(feature = "cpu")]
use bevy_asset::Assets;
#[cfg(feature = "cpu")]
use bevy_image::Image;
#[cfg(feature = "cpu")]
use bevy_render::render_resource::TextureFormat;
use bevy_window::SystemCursorIcon;
#[cfg(feature = "cpu")]
use bevy_window::{PrimaryWindow, Window, WindowResolution};
#[cfg(feature = "cpu")]
use pert_ui::FontData;
use pert_ui::{
    Color, Component, DrawError, Element, FontSource, Painter, Rect, RuntimeError, UpdateContext,
};
use std::time::Duration;

struct SolidPanel(Color);

impl Component for SolidPanel {
    fn update(&mut self, _: &mut UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, painter: &mut Painter) -> Result<(), DrawError> {
        painter.fill_rect(Rect::from_size(painter.size()), self.0);
        Ok(())
    }
}

#[cfg(feature = "cpu")]
fn noto_fonts() -> FontSource {
    FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )
    .expect("bundled Noto fonts are valid")
}

#[test]
fn host_paints_only_when_damaged_and_tracks_revision() {
    let mut host = PertUiHost::new(FontSource::none(), BackgroundPolicy::Theme);
    assert!(host.sync_viewport(320, 200, 2.0).unwrap());
    assert!(!host.sync_viewport(320, 200, 2.0).unwrap());

    host.mount_tree(Element::new("panel", SolidPanel(Color::ACCENT)))
        .unwrap();

    let first = host
        .tick_at(Duration::from_millis(16))
        .unwrap()
        .expect("initial tick paints a frame");
    assert_eq!(first.revision(), 1);
    assert_eq!(
        (first.extent().width(), first.extent().height()),
        (320, 200)
    );

    // A settled scene must not re-paint or bump revision.
    let second = host.tick_at(Duration::from_millis(32)).unwrap();
    assert!(second.is_none());
    assert_eq!(host.revision(), 1);

    // Resizing the viewport invalidates presentation and bumps revision.
    assert!(host.sync_viewport(640, 400, 2.0).unwrap());
    let third = host
        .tick_at(Duration::from_millis(48))
        .unwrap()
        .expect("resize triggers a fresh paint");
    assert_eq!(third.revision(), 2);
    assert_eq!(
        (third.extent().width(), third.extent().height()),
        (640, 400)
    );

    assert!(host.shutdown().is_empty());
    assert!(host.is_shut_down());
}

#[test]
fn transparent_background_policy_clears_root_alpha_to_zero() {
    let mut host = PertUiHost::new(FontSource::none(), BackgroundPolicy::Transparent);
    host.sync_viewport(64, 64, 1.0).unwrap();
    let frame = host
        .tick_at(Duration::ZERO)
        .unwrap()
        .expect("empty transparent scene still produces a frame");
    assert_eq!(frame.scene().background().alpha(), 0.0);
    assert!(host.shutdown().is_empty());
}

#[test]
fn cursor_mapping_covers_all_standard_icons() {
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Default),
        SystemCursorIcon::Default
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Text),
        SystemCursorIcon::Text
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::Pointer),
        SystemCursorIcon::Pointer
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::ResizeHorizontal),
        SystemCursorIcon::EwResize
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::ResizeVertical),
        SystemCursorIcon::NsResize
    );
    assert_eq!(
        map_cursor_icon(pert_ui::CursorIcon::NoDrop),
        SystemCursorIcon::NoDrop
    );
}

#[cfg(feature = "cpu")]
#[test]
fn plugin_runs_headless_bevy_app_and_uploads_srgb_texture() {
    let mut app = App::new();
    app.add_message::<AppExit>();
    #[cfg(feature = "winit")]
    app.add_message::<bevy_winit::RawWinitWindowEvent>();
    app.init_resource::<Assets<Image>>();
    app.add_plugins(PertUiPlugin::with_config(
        PertUiConfig::new()
            .with_font_source(noto_fonts())
            .with_background(BackgroundPolicy::Theme),
    ));

    // Spawn a synthetic primary window with physical size 160x100 at scale 2.0.
    app.world_mut().spawn((
        Window {
            resolution: WindowResolution::new(160, 100).with_scale_factor_override(2.0),
            ..Default::default()
        },
        PrimaryWindow,
    ));

    // Mount a pert-ui tree onto the NonSend host.
    {
        let mut host = app.world_mut().non_send_mut::<PertUiHost>();
        host.mount_tree(Element::new("root", SolidPanel(Color::ACCENT)))
            .unwrap();
    }

    app.update();

    let diagnostics = app.world().resource::<PertUiDiagnostics>();
    assert_eq!(diagnostics.error_count, 0, "{:?}", diagnostics.last_error);

    let latest = app.world().resource::<PertUiLatestFrame>();
    let frame = latest.frame.as_ref().expect("first update painted a frame");
    assert_eq!(frame.revision(), 1);

    let texture = app.world().resource::<PertUiTexture>();
    assert_eq!(texture.uploaded_revision, 1);
    let handle = texture.image.as_ref().expect("CPU texture was created");
    let images = app.world().resource::<Assets<Image>>();
    let image = images.get(handle).expect("Image asset exists");
    assert_eq!(image.texture_descriptor.size.width, 160);
    assert_eq!(image.texture_descriptor.size.height, 100);
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
    assert_eq!(image.data.as_ref().map(Vec::len), Some(160 * 100 * 4));

    // A second update with no changes keeps revision and avoids re-uploading.
    app.update();
    assert_eq!(app.world().resource::<PertUiTexture>().uploaded_revision, 1);

    // Sending AppExit cleanly shuts down the pert-ui runtime.
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert!(app.world().non_send::<PertUiHost>().is_shut_down());
}
