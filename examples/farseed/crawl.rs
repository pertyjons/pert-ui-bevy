//! The text in the about window, which rolls away among the stars.
//!
//! The text is a second `pert-ui` runtime without a window. It is painted once
//! into a texture of its own, which Bevy moves along a tilted plane. A camera of
//! its own shows it, only where the panels leave an opening.

use super::{
    console::{Console, Page},
    scene::{SceneAssets, sub_view},
    theme::Era,
    typefaces,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::{
        Viewport,
        visibility::{NoFrustumCulling, RenderLayers},
    },
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use pert_ui::{FontSource, RuntimeError, TextStyle, component as ui};
use pert_ui_bevy::{BackgroundPolicy, PertUiCpuPresenter, PertUiHost, PertUiTexture};
use std::{cell::Cell, rc::Rc, time::Duration};

/// What only the camera of this window sees.
const LAYER: usize = 1;

/// Size of the window when the demo starts, in logical pixels.
pub(crate) const ABOUT_SIZE: [u16; 2] = [860, 580];
/// The least size of the window, in logical pixels.
pub(crate) const LEAST_SIZE: [u16; 2] = [560, 320];

/// A part of the text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Passage {
    Title(&'static str),
    Subtitle(&'static str),
    Paragraph(&'static str),
}

const TEXT: [Passage; 10] = [
    Passage::Title("FARSEED"),
    Passage::Subtitle("General information"),
    Passage::Paragraph(
        "This programme displays star systems. There are one million of them, numbered from \
         zero. The particulars of each system are calculated from its number and are not \
         stored.",
    ),
    Passage::Paragraph(
        "The panels are provided by PERT-UI, a user interface library written in Rust. It is \
         responsible for layout, text and keyboard input. Panels are redrawn only when their \
         contents have changed.",
    ),
    Passage::Paragraph(
        "The planets are provided by BEVY, a game engine written in Rust. It is responsible \
         for the window, the timing and the lighting.",
    ),
    Passage::Paragraph(
        "The two are connected by PERT-UI-BEVY, which is a plugin. It passes input in one \
         direction and images in the other. The controls on the panels may be used to adjust \
         the planets.",
    ),
    Passage::Paragraph(
        "The plugin is at an early stage of development. The panels in the window are drawn \
         by the graphics card. Input methods and additional windows are not supported at \
         present.",
    ),
    Passage::Paragraph(
        "This text is also a PERT-UI surface. It is drawn once and is then moved by Bevy.",
    ),
    Passage::Paragraph(
        "The typefaces are Michroma, Chakra Petch and Share Tech Mono. They are supplied \
         under the SIL Open Font License.",
    ),
    Passage::Paragraph("This concludes the information."),
];

/// Pixels across the texture.
const WIDTH: u32 = 1024;
/// The least that every device can be expected to take.
const MAX_HEIGHT: u32 = 4096;
/// Pixels per logical pixel, which makes the text large.
const SCALE: f64 = 3.6;
/// Logical pixels above and below the text, which stay clear.
const MARGIN: f32 = 6.0;

/// Width of the text in the scene, and length of the plane it rolls along.
const PLANE: Vec2 = Vec2::new(5.6, 46.0);
/// Where the near edge of the plane is, just below the picture.
const NEAR: Vec3 = Vec3::new(0.0, -3.1, -3.04);
/// How steeply the plane rises, in radians.
const RISE: f32 = 0.2;
/// Distance a second.
const SPEED: f32 = 0.95;
/// How far the text has come when the page opens.
const HEAD_START: f32 = 4.4;

/// The whole text, in lines as wide as the component.
struct Crawl {
    /// Height the text took when it was last painted.
    height: Rc<Cell<f32>>,
}

impl ui::Component for Crawl {
    fn update(&mut self, _: &mut ui::UpdateContext) -> Result<(), RuntimeError> {
        Ok(())
    }

    fn paint(&self, p: &mut ui::Painter) -> Result<(), ui::DrawError> {
        let width = p.size().width();
        let mut y = MARGIN;
        for passage in TEXT {
            y += match passage {
                Passage::Title(text) => centered(p, text, TextStyle::Heading, y)? + 2.0,
                Passage::Subtitle(text) => centered(p, text, TextStyle::Body, y)? + 22.0,
                Passage::Paragraph(text) => justified(p, text, width, y)? + 13.0,
            };
        }
        self.height.set(y + MARGIN);
        Ok(())
    }
}

/// Paints one line and returns its height. The color comes from the material.
fn centered(
    p: &mut ui::Painter,
    text: &str,
    style: TextStyle,
    y: f32,
) -> Result<f32, ui::DrawError> {
    let line = p.text(text, None, style)?;
    let x = (p.size().width() - line.size().width()) / 2.0;
    line.paint(p, ui::Point::new(x, y)?, ui::Color::WHITE)?;
    Ok(line.size().height())
}

/// Paints a paragraph with both edges straight and returns its height.
fn justified(p: &mut ui::Painter, text: &str, width: f32, y: f32) -> Result<f32, ui::DrawError> {
    let space = 4.0;
    let mut lines = vec![(Vec::new(), 0.0)];
    let mut height = 0.0_f32;
    for word in text.split_whitespace() {
        let word = p.text(word, None, TextStyle::Body)?;
        let length = word.size().width();
        height = height.max(word.size().height());
        match lines.last_mut() {
            Some((words, taken)) if *taken + space + length <= width => {
                *taken += length + if words.is_empty() { 0.0 } else { space };
                words.push(word);
            }
            _ => lines.push((vec![word], length)),
        }
    }
    let last = lines.len() - 1;
    for (index, (words, taken)) in lines.iter().enumerate() {
        let gaps = words.len().saturating_sub(1).max(1) as f32;
        let spare = width - taken;
        // The last line keeps its length and is centered.
        let (mut x, extra) = if index == last {
            (spare / 2.0, 0.0)
        } else {
            (0.0, spare / gaps)
        };
        for word in words {
            let at = ui::Point::new(x, y + index as f32 * height)?;
            word.paint(p, at, ui::Color::WHITE)?;
            x += word.size().width() + space + extra;
        }
    }
    Ok(lines.len() as f32 * height)
}

/// Paints the text in white on nothing, as high as it needs to be.
pub(crate) fn picture() -> Result<Image> {
    let mut host = PertUiHost::new(FontSource::none());
    host.apply_background(BackgroundPolicy::Transparent)?;
    typefaces::apply(host.runtime())?;
    let height = Rc::new(Cell::new(0.0));
    let crawl = Crawl {
        height: height.clone(),
    };
    host.mount_tree(ui::Element::new("crawl", crawl))?;
    // Once to learn the height, and once in a texture of that height.
    host.sync_viewport(WIDTH, MAX_HEIGHT, SCALE)?;
    host.tick_at(Duration::ZERO)?;
    let needed = (f64::from(height.get()) * SCALE).ceil() as u32;
    host.sync_viewport(WIDTH, needed.clamp(1, MAX_HEIGHT), SCALE)?;
    host.tick_at(Duration::from_millis(1))?;

    let (mut texture, mut images) = (PertUiTexture::default(), Assets::<Image>::default());
    if let Some(frame) = host.latest_frame() {
        PertUiCpuPresenter::new().sync_frame(frame, &mut texture, &mut images)?;
    }
    let mut image = texture
        .image()
        .and_then(|handle| images.remove(handle))
        .ok_or("the text was not painted")?;
    add_smaller_levels(&mut image);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    });
    Ok(image)
}

/// Halves the picture again and again, so that far text is calm and not jagged.
fn add_smaller_levels(image: &mut Image) {
    let size = image.texture_descriptor.size;
    let (mut width, mut height) = (size.width as usize, size.height as usize);
    let Some(data) = &mut image.data else {
        return;
    };
    let (mut start, mut levels) = (0, 1);
    while width > 1 || height > 1 {
        let (half_width, half_height) = ((width / 2).max(1), (height / 2).max(1));
        let end = data.len();
        data.reserve(half_width * half_height * 4);
        for y in 0..half_height {
            for x in 0..half_width {
                for channel in 0..4 {
                    let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .into_iter()
                        .map(|(right, down)| {
                            let x = (2 * x + right).min(width - 1);
                            let y = (2 * y + down).min(height - 1);
                            u32::from(data[start + (y * width + x) * 4 + channel])
                        })
                        .sum();
                    data.push((sum / 4) as u8);
                }
            }
        }
        (start, width, height) = (end, half_width, half_height);
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
}

/// The plane, from its near edge into the distance, where it fades. A distance
/// along it is `1 / length` of the texture, upward.
fn plane_mesh(length: f32) -> Mesh {
    const ROWS: u16 = 40;
    let (mut positions, mut uvs, mut colors) = (Vec::new(), Vec::new(), Vec::new());
    let mut triangles = Vec::new();
    let along = Vec3::new(0.0, RISE.sin(), -RISE.cos());
    for row in 0..=ROWS {
        let share = f32::from(row) / f32::from(ROWS);
        let distance = share * PLANE.y;
        let alpha = ((1.0 - share) * 1.7).min(1.0).powi(2);
        for side in [0.0, 1.0] {
            let across = Vec3::X * (side - 0.5) * PLANE.x;
            positions.push((NEAR + along * distance + across).to_array());
            uvs.push([side, -distance / length]);
            // Premultiplied, like the texture.
            colors.push([alpha; 4]);
        }
        if row < ROWS {
            let at = row * 2;
            triangles.extend([at, at + 1, at + 2, at + 2, at + 1, at + 3]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U16(triangles))
}

/// The text once it has been painted.
#[derive(Component)]
pub(crate) struct Rolling {
    /// Length of the text in the scene.
    length: f32,
    progress: f32,
    text: Handle<StandardMaterial>,
    sky: Handle<StandardMaterial>,
    apron: Handle<StandardMaterial>,
}

/// The camera that looks at the text.
#[derive(Component)]
pub(crate) struct Eye;

/// Hides the text below the opening, where the window has its lower edge. It is
/// one unit from the camera.
#[derive(Component)]
pub(crate) struct Apron;

const APRON: Vec2 = Vec2::new(12.0, 4.0);

/// Paints the text and sets up what surrounds it, the first time it is shown.
pub(crate) fn unroll(
    mut commands: Commands,
    console: NonSend<Console>,
    scene: Res<SceneAssets>,
    rolling: Query<(), With<Rolling>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    console.remember_page()?;
    if console.page.get()? != Page::About || !rolling.is_empty() {
        return Ok(());
    }
    let image = picture()?;
    let size = image.size_f32();
    let length = size.y / size.x * PLANE.x;
    let unlit = StandardMaterial {
        unlit: true,
        cull_mode: None,
        ..default()
    };
    let text = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(image)),
        alpha_mode: AlphaMode::Premultiplied,
        ..unlit.clone()
    });
    let (sky, apron) = (materials.add(unlit.clone()), materials.add(unlit));
    let layer = RenderLayers::layer(LAYER);
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 1,
            // Keeps what the other camera drew outside the window.
            clear_color: ClearColorConfig::None,
            is_active: false,
            ..default()
        },
        // The colors are those of the panels.
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::from(PerspectiveProjection::default()),
        layer.clone(),
        Eye,
    ));
    // Beyond the stars, which are 300 away.
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(4_000.0, 2_000.0))),
        MeshMaterial3d(sky.clone()),
        Transform::from_xyz(0.0, 0.0, -400.0),
        layer.clone(),
    ));
    commands.spawn((
        Mesh3d(scene.stars()),
        MeshMaterial3d(scene.lines()),
        NoFrustumCulling,
        layer.clone(),
    ));
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::from_size(APRON))),
        MeshMaterial3d(apron.clone()),
        NoFrustumCulling,
        layer.clone(),
        Apron,
    ));
    commands.spawn((
        Mesh3d(meshes.add(plane_mesh(length))),
        MeshMaterial3d(text.clone()),
        NoFrustumCulling,
        layer,
        Rolling {
            length,
            progress: HEAD_START,
            text,
            sky,
            apron,
        },
    ));
    Ok(())
}

/// Moves the text while the page is open, from the beginning each time.
pub(crate) fn roll(
    console: NonSend<Console>,
    time: Res<Time>,
    mut rolling: Single<&mut Rolling>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> Result {
    if console.page.get()? != Page::About {
        rolling.progress = HEAD_START;
        return Ok(());
    }
    // Begins again when the end has reached the far edge.
    rolling.progress = (rolling.progress + SPEED * time.delta_secs()) % (rolling.length + PLANE.y);
    let (text, sky, apron) = match console.era.get()? {
        Era::Survey => (
            Color::srgb_u8(255, 176, 58),
            Color::srgb_u8(3, 6, 13),
            Color::srgb_u8(17, 29, 48),
        ),
        Era::Retro => (Color::WHITE, Color::BLACK, Color::BLACK),
    };
    for (material, color) in [(&rolling.sky, sky), (&rolling.apron, apron)] {
        if let Some(mut material) = materials.get_mut(material) {
            material.base_color = color;
        }
    }
    if let Some(mut material) = materials.get_mut(&rolling.text) {
        let share = rolling.progress / rolling.length;
        material.uv_transform = Affine2::from_translation(Vec2::new(0.0, share));
        material.base_color = text;
    }
    Ok(())
}

/// Points the camera of the text at the window, wherever it was moved.
pub(crate) fn aim(
    console: NonSend<Console>,
    host: NonSend<PertUiHost>,
    window: Single<&Window>,
    eye: Single<(&mut Camera, &mut Projection), With<Eye>>,
    mut apron: Single<&mut Transform, With<Apron>>,
) -> Result {
    let (mut camera, mut projection) = eye.into_inner();
    let ui = host.runtime();
    let scale = ui.viewport().scale() as f32;
    let place = |id| -> Result<Option<Rect>> {
        Ok(ui.bounds(id)?.map(|bounds| {
            let corner = Vec2::new(bounds.x(), bounds.y());
            let size = Vec2::new(bounds.width(), bounds.height());
            Rect::from_corners(corner * scale, (corner + size) * scale)
        }))
    };
    let about = &console.about;
    let places = (
        place(&about.layer)?,
        place(&about.frame)?,
        place(&about.opening)?,
    );
    let (Some(layer), Some(frame), Some(opening)) = places else {
        return Ok(());
    };
    // A viewport must not reach outside the window.
    let whole = Rect::from_corners(Vec2::ZERO, window.physical_size().as_vec2());
    let seen = frame.intersect(layer).intersect(whole);
    let (from, to) = (seen.min.round().as_uvec2(), seen.max.round().as_uvec2());
    let size = to.saturating_sub(from);
    let view = sub_view(
        [
            opening.min.x - from.x as f32,
            opening.min.y - from.y as f32,
            opening.width(),
            opening.height(),
        ],
        size,
    );
    camera.is_active = console.page.get()? == Page::About && view.is_some();
    if !camera.is_active {
        return Ok(());
    }
    camera.sub_camera_view = view;
    camera.viewport = Some(Viewport {
        physical_position: from,
        physical_size: size,
        ..default()
    });
    // Looks wider in a narrow window, which would otherwise cut the lines, and
    // closer in a wide one.
    let aspect = opening.width() / opening.height();
    let half = 20_f32.to_radians().tan() * (1.35 / aspect).clamp(0.78, 1.6);
    if let Projection::Perspective(perspective) = &mut *projection {
        perspective.fov = 2.0 * half.atan();
    }
    apron.translation = Vec3::new(0.0, -half - APRON.y / 2.0, -1.0);
    Ok(())
}
