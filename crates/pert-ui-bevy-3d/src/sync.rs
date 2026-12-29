//! Brings the entities in step with the scene, and changes only what differs.

use crate::{
    SolidCanvas, SolidDiagnostics, SolidError, SolidLayout, SolidStats, SolidUi, SolidWidget,
    content::Contents,
    form::{self, Corners, CutSides, Form, reaches_corner},
    glow::{self, Covered, Glow, KeptGlow, Source},
    ink::{Ink, Shade, Stores, color_image, coverage_image},
    material::{Clips, MaterialKey, Order, PictureKey, Round, SolidMaterial},
    stack::{Area, Stack, Top, edges},
    tree::{ComponentId, Node, Tree, extent},
};
use bevy_asset::{AssetEvent, AssetId, Assets, Handle};
use bevy_camera::visibility::Visibility;
use bevy_ecs::{
    change_detection::DetectChanges,
    component::Component,
    entity::Entity,
    hierarchy::ChildOf,
    message::{MessageReader, MessageWriter},
    name::Name,
    query::With,
    resource::Resource,
    system::{Commands, NonSendMut, Query, Res, ResMut, Single, SystemParam},
};
use bevy_image::Image;
use bevy_light::NotShadowCaster;
use bevy_math::{Vec2, Vec3};
use bevy_mesh::{Mesh, Mesh3d};
use bevy_pbr::MeshMaterial3d;
use bevy_platform::collections::{HashMap, HashSet};
use bevy_transform::components::{GlobalTransform, Transform};
use bevy_window::RequestRedraw;
use pert_ui::SemanticRole;
use pert_ui_bevy::{FrameRevision, PertUiExternalTextures, PertUiFrame};
use pert_ui_scene::{
    Border, Color, DisplayList, DrawCommand, ExternalTextureId, ImageSampling, LayerClip,
    MaskBlend, MaskImage, Paint, QuarterTurn, RasterImage, RecordedPaint, Rect, ShadowCaster,
    ShapeGeometry, VectorGeometry, VectorId,
};

use std::sync::Arc;

/// Heights in logical pixels.
mod height {
    /// Panels and other large surfaces.
    pub(super) const PANEL: f32 = 5.0;
    /// Lines, dots and other small marks.
    pub(super) const MARK: f32 = 1.2;
    pub(super) const BUTTON: f32 = 7.0;
    pub(super) const SLIDER_TRACK: f32 = 2.0;
    pub(super) const SLIDER_THUMB: f32 = 9.0;
    pub(super) const SWITCH_TRACK: f32 = 3.0;
    pub(super) const SWITCH_THUMB: f32 = 6.0;
    pub(super) const TRIANGLE: f32 = 2.0;
    /// How far a border rises above what it surrounds.
    pub(super) const BORDER: f32 = 0.8;
    /// How far a picture floats above what is below it.
    pub(super) const PICTURE: f32 = 0.4;
    /// Popups lie at least this far above the interface, and above each other.
    pub(super) const SURFACE: f32 = 40.0;
}
/// Surfaces that are smaller than this one way are marks.
const SMALL: f32 = 26.0;

/// A mesh of the interface.
#[derive(Clone, Copy, Component, Debug, PartialEq)]
pub(crate) struct SolidPiece {
    /// The component it belongs to, or the canvas.
    pub(crate) parent: Entity,
    pub(crate) rise: Rise,
    /// What straight clips leave of it, in the space of the parent but with y down.
    /// The mesh can be larger.
    seen: Area,
}

impl SolidPiece {
    /// Whether something at `local`, in the space of the parent, can be seen.
    pub(crate) fn shows(&self, local: Vec3) -> bool {
        /// Things at the edge count.
        const EDGE: f32 = 0.5;
        let [x, y, width, height] = self.seen;
        (x - EDGE..=x + width + EDGE).contains(&local.x)
            && (y - EDGE..=y + height + EDGE).contains(&-local.y)
    }
}

/// A command among those of its component, in drawing order.
type PieceId = (Option<ComponentId>, u32);

struct Piece {
    entity: Entity,
    part: SolidPiece,
    mesh: Form,
    material: MaterialKey,
    at: Vec3,
}

struct Widget {
    entity: Entity,
    parent: Option<ComponentId>,
    at: Vec2,
}

/// What the entities show.
#[derive(Clone, Copy, PartialEq)]
struct View {
    canvas: Entity,
    revision: FrameRevision,
    spread: f32,
    /// More than any two parts are apart in the world.
    reach: f32,
}

/// The entities in the scene and the assets they use.
#[derive(Default, Resource)]
pub(crate) struct Shown {
    view: Option<View>,
    widgets: HashMap<ComponentId, Widget>,
    pieces: HashMap<PieceId, Piece>,
    meshes: HashMap<Form, Handle<Mesh>>,
    materials: HashMap<MaterialKey, Handle<SolidMaterial>>,
    /// What vectors cover, or `None` if nothing of them shows.
    vectors: Contents<VectorKey, VectorGeometry, Option<Covered>>,
    /// The external textures in the scene, and the images they had.
    externals: HashMap<ExternalTextureId, Option<AssetId<Image>>>,
    glows: Contents<[u32; 4], KeptGlow, Option<Covered>>,
    masks: Contents<u64, MaskImage, Handle<Image>>,
    images: Contents<(u64, ImageSampling), RasterImage, Handle<Image>>,
    ramps: Contents<u64, Shade, Handle<Image>>,
    /// Whose interface it is. It cannot be another's while this is held.
    ui: Option<Arc<()>>,
}

/// Something to show.
struct Wanted {
    owner: Option<ComponentId>,
    mesh: Form,
    material: MaterialKey,
    /// From the upper left corner of the owner, with y up.
    at: Vec3,
    rise: Rise,
    /// As in [`SolidPiece`].
    seen: Area,
}

/// What the application decides about the look.
#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    layout: Res<'w, SolidLayout>,
    textures: Option<Res<'w, PertUiExternalTextures>>,
    /// Whether the canvas is hidden can be up to what it is in.
    around: Query<'w, 's, (&'static Visibility, Option<&'static ChildOf>)>,
}

/// What came of an update.
#[derive(SystemParam)]
pub(crate) struct Report<'w> {
    stats: ResMut<'w, SolidStats>,
    diagnostics: ResMut<'w, SolidDiagnostics>,
}

/// The entities of the interface, and the means to change them.
#[derive(SystemParam)]
pub(crate) struct Entities<'w, 's> {
    placed: Query<'w, 's, (&'static mut SolidWidget, &'static mut Transform)>,
    commands: Commands<'w, 's>,
}

pub(crate) fn sync(
    ui: Option<NonSendMut<SolidUi>>,
    canvas: Option<Single<(Entity, &GlobalTransform), With<SolidCanvas>>>,
    sources: Sources,
    mut shown: ResMut<Shown>,
    mut stores: Stores,
    mut report: Report,
    mut entities: Entities,
) {
    let Sources {
        layout,
        textures,
        around,
    } = sources;
    let canvas = canvas.map(|canvas| *canvas);
    if (ui.is_none() || canvas.is_none()) && shown.view.is_some() {
        shown.clear(&mut entities.commands);
        *report.stats = SolidStats {
            updates: report.stats.updates.saturating_add(1),
            ..SolidStats::default()
        };
    }
    let Some(mut ui) = ui else {
        return;
    };
    let unseen = canvas.is_none_or(|(canvas, _)| is_hidden(canvas, &around));
    if let Err(error) = ui.set_unseen(unseen) {
        report.diagnostics.record(&error);
    }
    let same_ui = shown.ui.as_ref();
    let same_ui = same_ui.is_some_and(|identity| Arc::ptr_eq(identity, ui.identity()));
    if let Err(error) = ui.host_mut().tick_now() {
        report.diagnostics.record(&error);
    }
    let Some((canvas, place)) = canvas else {
        // Its timers still run.
        ui.forget();
        return;
    };
    let Some(frame) = ui.host().latest_frame().cloned() else {
        return;
    };
    let [_, _, width, height] = window_area(&frame);
    let across = Vec2::new(width, height).length() * place.scale().abs().max_element();
    let view = View {
        canvas,
        revision: frame.revision(),
        spread: layout.spread(),
        // In steps, so that a canvas can grow without new materials each time.
        reach: across.max(f32::MIN_POSITIVE).log2().ceil().exp2(),
    };
    // New pixels in the same image need no other entities.
    let same_textures = !textures.as_ref().is_some_and(DetectChanges::is_changed)
        || shown.externals.iter().all(|(id, image)| {
            let textures = textures.as_ref();
            textures
                .and_then(|textures| textures.image(*id))
                .map(Handle::id)
                == *image
        });
    if shown.view == Some(view) && same_ui && same_textures {
        return;
    }
    if !same_ui || shown.view.is_some_and(|old| old.canvas != view.canvas) {
        shown.clear(&mut entities.commands);
    }
    // Also after an error, or every update would report it again.
    shown.view = Some(view);
    shown.ui = Some(ui.identity().clone());

    shown.externals.clear();
    let tree = Tree::read(ui.host().runtime(), &ui.tree);
    let mut builder = Builder {
        scene: frame.scene(),
        tree: &tree,
        view,
        textures: textures.as_deref(),
        stores: &mut stores,
        stack: Stack::default(),
        layers: Vec::new(),
        wanted: Vec::new(),
        unsupported: 0,
        shown: &mut shown,
    };
    if let Err(error) = builder.build() {
        report.diagnostics.record(&error);
    }
    let Builder {
        wanted,
        unsupported,
        stack,
        ..
    } = builder;

    let mut latest = SolidStats {
        updates: report.stats.updates.saturating_add(1),
        widgets: tree.nodes().len(),
        unsupported,
        ..SolidStats::default()
    };
    shown.place_widgets(&tree, view.canvas, &mut entities);
    shown.place_pieces(&wanted, view.canvas, &mut latest, &mut entities.commands);
    shown.vectors.sweep();
    shown.glows.sweep();
    shown.masks.sweep();
    shown.images.sweep();
    shown.ramps.sweep();
    *report.stats = latest;
    ui.tree = tree;
    ui.stack = stack;
    let widgets = shown.widgets.iter();
    ui.entities = widgets.map(|(id, widget)| (*id, widget.entity)).collect();
}

/// Whether the application has hidden the canvas, or something that it is in.
fn is_hidden(canvas: Entity, around: &Query<(&Visibility, Option<&ChildOf>)>) -> bool {
    let mut next = Some(canvas);
    while let Some((visibility, outer)) = next.and_then(|entity| around.get(entity).ok()) {
        match visibility {
            Visibility::Hidden => return true,
            Visibility::Visible => return false,
            Visibility::Inherited => next = outer.map(ChildOf::parent),
        }
    }
    false
}

/// Binds external images again that have been made anew, for example with another
/// size. Bevy keeps showing the old ones in materials that do not change.
pub(crate) fn follow_images(
    mut changes: MessageReader<AssetEvent<Image>>,
    shown: Res<Shown>,
    mut materials: ResMut<Assets<SolidMaterial>>,
) {
    for change in changes.read() {
        let AssetEvent::Modified { id } = change else {
            continue;
        };
        if !shown.uses(*id) {
            continue;
        }
        for (key, material) in &shown.materials {
            let affected =
                matches!(key.picture_key(), Some(PictureKey::External(image, _)) if image == *id);
            if affected && let Some(mut material) = materials.get_mut(material) {
                // Reaching for it marks it as changed.
                let _: &mut SolidMaterial = &mut material;
            }
        }
    }
}

/// Asks for the update in which [`follow_images`] hears of a new image. Bevy tells
/// of it at the end of the one that made it.
pub(crate) fn expect_images(
    mut changes: MessageReader<AssetEvent<Image>>,
    shown: Res<Shown>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let used = |change: &AssetEvent<Image>| matches!(change, AssetEvent::Modified { id } if shown.uses(*id));
    if changes.read().filter(|change| used(change)).count() > 0 {
        redraw.write(RequestRedraw);
    }
}

impl Shown {
    /// Whether `image` is behind an external texture in the scene.
    fn uses(&self, image: AssetId<Image>) -> bool {
        self.externals.values().any(|known| *known == Some(image))
    }

    fn clear(&mut self, commands: &mut Commands) {
        let widgets = self.widgets.values().map(|widget| widget.entity);
        for entity in widgets.chain(self.pieces.values().map(|piece| piece.entity)) {
            commands.entity(entity).try_despawn();
        }
        *self = Self::default();
    }

    /// Gives each component an entity below that of its parent.
    fn place_widgets(
        &mut self,
        tree: &Tree,
        canvas: Entity,
        Entities { placed, commands }: &mut Entities,
    ) {
        for node in tree.nodes() {
            let corner = node.parent.and_then(|parent| tree.get(parent));
            let [x, y, ..] = corner.map_or([0.0; 4], |parent| parent.area);
            let at = Vec2::new(node.area[0] - x, y - node.area[1]);
            match self.widgets.get_mut(&node.id) {
                Some(widget) => {
                    if let Ok((mut shown, mut transform)) = placed.get_mut(widget.entity) {
                        if shown.role != node.role {
                            shown.role = node.role;
                        }
                        if widget.at != at {
                            // Its height belongs to `lift`.
                            transform.translation = at.extend(transform.translation.z);
                            widget.at = at;
                        }
                    }
                    // The parent can come later in the tree, so it follows below.
                }
                None => {
                    let shown = SolidWidget {
                        id: node.id,
                        role: node.role,
                        lift: 0.0,
                        lift_target: 0.0,
                    };
                    let entity = commands.spawn((
                        shown,
                        Name::new(node.key.clone()),
                        Transform::from_translation(at.extend(0.0)),
                        Visibility::default(),
                        ChildOf(canvas),
                    ));
                    let widget = Widget {
                        entity: entity.id(),
                        parent: None,
                        at,
                    };
                    self.widgets.insert(node.id, widget);
                }
            }
        }
        for node in tree.nodes() {
            let parent = node.parent.and_then(|parent| self.widgets.get(&parent));
            let parent = parent.map_or(canvas, |parent| parent.entity);
            if let Some(widget) = self.widgets.get_mut(&node.id)
                && widget.parent != node.parent
            {
                commands.entity(widget.entity).insert(ChildOf(parent));
                widget.parent = node.parent;
            }
        }
        self.widgets.retain(|id, widget| {
            let mounted = tree.get(*id).is_some();
            if !mounted {
                commands.entity(widget.entity).try_despawn();
            }
            mounted
        });
    }

    fn place_pieces(
        &mut self,
        wanted: &[Wanted],
        canvas: Entity,
        stats: &mut SolidStats,
        commands: &mut Commands,
    ) {
        let mut counts: HashMap<Option<ComponentId>, u32> = HashMap::default();
        let mut used: HashSet<PieceId> = HashSet::default();
        for want in wanted {
            let count = counts.entry(want.owner).or_default();
            let id = (want.owner, *count);
            *count += 1;
            used.insert(id);
            let (Some(mesh), Some(material)) = (
                self.meshes.get(&want.mesh),
                self.materials.get(&want.material),
            ) else {
                continue;
            };
            let look = (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()));
            let place = Transform::from_translation(want.at);
            if let Some(piece) = self.pieces.get_mut(&id) {
                if (piece.mesh, piece.material) != (want.mesh, want.material) {
                    let mut entity = commands.entity(piece.entity);
                    entity.insert(look);
                    if want.material.casts_shadow() {
                        entity.remove::<NotShadowCaster>();
                    } else {
                        entity.insert(NotShadowCaster);
                    }
                    (piece.mesh, piece.material) = (want.mesh, want.material);
                    stats.reshaped += 1;
                }
                let part = SolidPiece {
                    parent: piece.part.parent,
                    rise: want.rise,
                    seen: want.seen,
                };
                if piece.part != part {
                    commands.entity(piece.entity).insert(part);
                    piece.part = part;
                }
                if piece.at != want.at {
                    commands.entity(piece.entity).insert(place);
                    piece.at = want.at;
                    stats.moved += 1;
                }
                continue;
            }
            let owner = want.owner.and_then(|owner| self.widgets.get(&owner));
            let parent = owner.map_or(canvas, |widget| widget.entity);
            let part = SolidPiece {
                parent,
                rise: want.rise,
                seen: want.seen,
            };
            let mut entity = commands.spawn((look, place, part, ChildOf(parent)));
            if !want.material.casts_shadow() {
                entity.insert(NotShadowCaster);
            }
            let piece = Piece {
                entity: entity.id(),
                mesh: want.mesh,
                material: want.material,
                at: want.at,
                part,
            };
            self.pieces.insert(id, piece);
            stats.spawned += 1;
        }
        self.pieces.retain(|id, piece| {
            let kept = used.contains(id);
            if !kept {
                commands.entity(piece.entity).try_despawn();
                stats.removed += 1;
            }
            kept
        });
        stats.pieces = self.pieces.len();

        // Dropping the last handle frees the asset.
        let meshes: HashSet<Form> = wanted.iter().map(|want| want.mesh).collect();
        self.meshes.retain(|key, _| meshes.contains(key));
        let materials: HashSet<MaterialKey> = wanted.iter().map(|want| want.material).collect();
        self.materials.retain(|key, _| materials.contains(key));
    }
}

/// The whole interface, in logical pixels.
fn window_area(frame: &PertUiFrame) -> Area {
    let viewport = frame.scene().viewport();
    [0.0, 0.0, viewport.width(), viewport.height()]
}

/// What the coverage of a vector depends on, as bits, except whether its path is
/// filled or drawn as a line.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct VectorKey {
    content: u64,
    origin: [u32; 2],
    scale: u32,
    clip: Option<[u32; 4]>,
    /// Width, height and pixels for each logical one.
    viewport: ([u32; 2], u64),
}

/// Turns the commands of a scene into meshes and places.
struct Builder<'a, 'w> {
    scene: &'a DisplayList,
    tree: &'a Tree,
    view: View,
    textures: Option<&'a PertUiExternalTextures>,
    shown: &'a mut Shown,
    stores: &'a mut Stores<'w>,
    stack: Stack,
    /// The open layers.
    layers: Vec<Layer>,
    wanted: Vec<Wanted>,
    unsupported: usize,
}

#[derive(Clone, Copy)]
struct Layer {
    opacity: f32,
    clip: Option<LayerClip>,
}

/// Where a command draws.
#[derive(Clone, Copy)]
struct Site<'a> {
    owner: Option<&'a Node>,
    opacity: f32,
    /// Before it is clipped.
    whole: Area,
    /// What the straight clips leave.
    seen: Area,
}

fn middle([x, y, width, height]: Area) -> Vec2 {
    Vec2::new(x + width / 2.0, y + height / 2.0)
}

const fn size(area: Area) -> Vec2 {
    Vec2::new(area[2], area[3])
}

impl Site<'_> {
    fn cut(&self) -> CutSides {
        let (whole, seen) = (self.whole, self.seen);
        let far = |area: Area, i: usize| area[i] + area[i + 2];
        // Rounding can move an edge a little without a clip.
        CutSides {
            left: seen[0] > whole[0] + 0.1,
            top: seen[1] > whole[1] + 0.1,
            right: far(seen, 0) < far(whole, 0) - 0.1,
            bottom: far(seen, 1) < far(whole, 1) - 0.1,
        }
    }

    /// How thick a plate is, by what it is part of.
    fn thickness(&self) -> f32 {
        let [_, _, width, height] = self.seen;
        match self.owner.and_then(|owner| owner.control) {
            Some(SemanticRole::Button | SemanticRole::ComboBox) => height::BUTTON,
            Some(SemanticRole::Slider) if width > height * 3.0 => height::SLIDER_TRACK,
            Some(SemanticRole::Slider) => height::SLIDER_THUMB,
            Some(SemanticRole::Switch) if width > height * 1.3 => height::SWITCH_TRACK,
            Some(SemanticRole::Switch) => height::SWITCH_THUMB,
            _ if width.min(height) < SMALL => height::MARK,
            _ => height::PANEL,
        }
    }
}

impl<'a> Builder<'a, '_> {
    /// Shows what it can, and returns the first error.
    fn build(&mut self) -> Result<(), SolidError> {
        let mut result = Ok(());
        for command in self.scene.commands() {
            match command {
                DrawCommand::PushLayer { clip, opacity, .. } => self.layers.push(Layer {
                    opacity: self.opacity() * opacity.get(),
                    clip: *clip,
                }),
                DrawCommand::PopLayer => {
                    self.layers.pop();
                }
                // The lights of the scene cast them.
                DrawCommand::DrawShadow { color, .. } if !glows(*color) => {}
                DrawCommand::DrawMask {
                    blend: MaskBlend::Squared,
                    ..
                } => {}
                command => {
                    if let Err(error) = self.show(command)
                        && result.is_ok()
                    {
                        result = Err(error);
                    }
                }
            }
        }
        result
    }

    fn opacity(&self) -> f32 {
        self.layers.last().map_or(1.0, |layer| layer.opacity)
    }

    fn show(&mut self, command: &DrawCommand) -> Result<(), SolidError> {
        if self.opacity() <= 0.0 {
            // Nor may it be in the way of the pointer.
            return Ok(());
        }
        let Some((whole, clip)) = extent(self.scene, command) else {
            self.unsupported += 1;
            return Ok(());
        };
        let site = Site {
            owner: self.tree.owner(self.scene, command),
            opacity: self.opacity(),
            whole,
            seen: self.clipped(whole, clip)?,
        };
        // A glow reaches further than what casts it, and a line than its path.
        let wider = matches!(
            command,
            DrawCommand::DrawShadow { .. } | DrawCommand::DrawVector { .. }
        );
        if !wider && (site.seen[2] <= 0.0 || site.seen[3] <= 0.0) {
            return Ok(());
        }
        let shown = match *command {
            DrawCommand::FillRect { color, .. } => {
                self.show_box(site, Corners::SQUARE, Some(Paint::Solid(color)), None)
            }
            DrawCommand::DrawShape {
                geometry,
                fill,
                border,
                ..
            } => self.show_shape(site, geometry, fill, border),
            DrawCommand::DrawMask {
                mask,
                paint,
                turn,
                blend,
                ..
            } => match self.scene.mask(mask) {
                Some(mask) => self.show_mask(site, mask, paint, blend, (turn, Rise::Surface)),
                None => Ok(false),
            },
            DrawCommand::DrawVector {
                vector,
                origin,
                scale,
                paint,
                clip,
            } => {
                let place = VectorPlace {
                    vector,
                    origin,
                    scale,
                    clip,
                };
                self.show_vector(site, place, paint)
            }
            DrawCommand::DrawShadow { color, .. } => self.show_glow(site, command, color),
            DrawCommand::DrawImage {
                image,
                tint,
                sampling,
                turn,
                ..
            } => match self.scene.image(image) {
                Some(source) => {
                    let image = self.shown.images.find(
                        (source.content_key(), sampling),
                        |known| known == source,
                        || {
                            let image = color_image(source, sampling);
                            Ok::<_, SolidError>((source.clone(), self.stores.images.add(image)))
                        },
                    )?;
                    let look = Look {
                        ink: Ink::Plain(tint.channels()),
                        contrast: 0.0,
                        turn,
                        rise: Rise::Surface,
                    };
                    self.show_picture(site, PictureKey::Color(image.id()), &look, image)
                }
                None => Ok(false),
            },
            DrawCommand::DrawExternalTexture {
                texture,
                alpha,
                tint,
                turn,
                ..
            } => match self.external(texture) {
                Some(image) => {
                    let look = Look {
                        ink: Ink::Plain(tint.channels()),
                        contrast: 0.0,
                        turn,
                        rise: Rise::Surface,
                    };
                    let key = PictureKey::External(image.id(), alpha);
                    self.show_picture(site, key, &look, image.clone())
                }
                None => Ok(false),
            },
            _ => Ok(false),
        };
        self.unsupported += usize::from(!shown?);
        Ok(())
    }

    fn external(&mut self, texture: ExternalTextureId) -> Option<&'a Handle<Image>> {
        let image = self.textures.and_then(|textures| textures.image(texture));
        let known = image.map(Handle::id);
        self.shown.externals.insert(texture, known);
        image
    }

    /// What `clip` and the open layers leave of `area`, except for their corners.
    fn clipped(&self, area: Area, clip: Option<Rect>) -> Result<Area, SolidError> {
        let [x, y, width, height] = area;
        let mut left = Rect::new(x, y, width, height)?;
        if let Some(clip) = clip {
            left = left.intersection(clip);
        }
        for clip in self.layers.iter().filter_map(|layer| layer.clip) {
            let [x, y, width, height] = inside(clip);
            left = left.intersection(Rect::new(x, y, width, height)?);
        }
        Ok(left.values())
    }

    /// What hides parts of a mesh around `at`, which shows `site`.
    fn clips(&mut self, site: Site, at: Vec2, mut mesh: Outline) -> Clips {
        let mut clips = Clips::default();
        let edges =
            |[x, y, width, height]: Area| [x - at.x, y - at.y, x + width - at.x, y + height - at.y];
        if matches!(mesh, Outline::Whole) && site.cut().any() {
            clips.set_straight(edges(site.seen));
        }
        for clip in self.layers.iter().filter_map(|layer| layer.clip) {
            let around = inside(clip);
            let shape = Corners::new(clip.shape());
            let sizes = shape.signed(around, clip.inset().get());
            let taken = match &mut mesh {
                Outline::Plate(own) => own.adopt(site.seen, around, sizes),
                Outline::Frame(own) => {
                    let mut needed = *own;
                    needed.adopt(site.seen, around, sizes) && needed == *own
                }
                Outline::Whole | Outline::Straight => false,
            };
            let round = Round::new(edges(around), sizes);
            if !taken && reaches_corner(site.seen, around, sizes) && !clips.add_round(round) {
                self.unsupported += 1;
            }
        }
        clips
    }

    fn order(&self, below: Top, above: u16) -> Order {
        Order {
            level: below.level.saturating_add(above),
            reach: self.view.reach,
        }
    }

    /// The top that something at `site` which covers `areas` lies on.
    fn below(&self, site: Site, areas: &[Area]) -> Top {
        let surfaces = site.owner.map_or(0, |owner| owner.surfaces);
        let floor = f32::from(surfaces) * height::SURFACE;
        let mut below = self.stack.below(areas, floor);
        below.height += self.view.spread;
        below
    }

    /// These return `false` for what this crate does not know how to show.
    fn show_shape(
        &mut self,
        site: Site,
        geometry: ShapeGeometry,
        fill: Option<RecordedPaint>,
        border: Option<Border>,
    ) -> Result<bool, SolidError> {
        let (at, form, rise) = match geometry {
            ShapeGeometry::Rect { shape, .. } => {
                return self.show_box(site, Corners::new(shape), fill, border);
            }
            ShapeGeometry::InsetRect { shape, inset, .. } => {
                let inset = inset.get();
                let whole = inset_area(site.whole, inset);
                let [x, y, width, height] = site.seen;
                let seen = Rect::new(x, y, width, height)?;
                let [x, y, width, height] = whole;
                let seen = seen.intersection(Rect::new(x, y, width, height)?);
                let site = Site {
                    whole,
                    seen: seen.values(),
                    ..site
                };
                let corners = Corners::new(shape).inset(inset);
                return self.show_box(site, corners, fill, border);
            }
            ShapeGeometry::Arc(arc) => {
                let form = Form::tube(
                    arc.radius().get(),
                    arc.start_degrees(),
                    arc.sweep_degrees(),
                    arc.width().get(),
                );
                let at = Vec2::new(arc.center().x(), arc.center().y());
                (at, form, arc.width().get() / 2.0)
            }
            ShapeGeometry::Triangle(triangle) => {
                let at = middle(site.whole);
                let corners = triangle.vertices();
                let corners = corners.map(|p| Vec2::new(p.x() - at.x, at.y - p.y()));
                (at, Form::prism(corners, height::TRIANGLE), height::TRIANGLE)
            }
            _ => return Ok(false),
        };
        let Some(ink) = fill.and_then(|paint| Ink::new(self.scene, paint)) else {
            return Ok(false);
        };
        let clips = self.clips(site, at, Outline::Whole);
        let below = self.below(site, &[site.seen]);
        let order = self.order(below, 0);
        self.want_solid(site, (at, below.height), form, &ink, clips, order)?;
        self.stack
            .place(&[site.seen], Top::after(order.level, below.height + rise));
        Ok(true)
    }

    fn show_box(
        &mut self,
        site: Site,
        corners: Corners,
        fill: Option<RecordedPaint>,
        border: Option<Border>,
    ) -> Result<bool, SolidError> {
        if site.seen[2] <= 0.0 || site.seen[3] <= 0.0 {
            return Ok(true);
        }
        let ink = |paint| Ink::new(self.scene, paint);
        let edge = border.map(|border| (border.width().get(), ink(border.paint())));
        let (fill, edge) = match (fill.map(ink), edge) {
            (Some(None), _) | (_, Some((_, None))) => return Ok(false),
            (fill, edge) => (
                fill.flatten().filter(|ink| !ink.is_invisible()),
                edge.and_then(|(width, ink)| Some((width, ink?)))
                    .filter(|(width, ink)| *width > 0.0 && !ink.is_invisible()),
            ),
        };
        // A border alone is often drawn after what it surrounds.
        let covers = match (&fill, &edge) {
            (None, None) => return Ok(true),
            (None, Some((width, _))) => edges(site.seen, *width).to_vec(),
            (Some(_), _) => vec![site.seen],
        };
        let below = self.below(site, &covers);
        let thickness = site.thickness();
        if let Some(ink) = &fill {
            // A clip through a corner leaves a part of its shape to the shader.
            let through = corners.are_split(site.whole, site.seen);
            let area = if through { site.whole } else { site.seen };
            let at = middle(area);
            let mut corners = corners;
            let outline = if through {
                Outline::Whole
            } else {
                corners = corners.beside(site.cut());
                Outline::Plate(&mut corners)
            };
            let clips = self.clips(site, at, outline);
            let inset = edge.as_ref().map_or(0.0, |(width, _)| width * 0.5);
            let form = Form::plate(size(area), corners, inset, thickness);
            let order = self.order(below, 0);
            self.want_solid(site, (at, below.height), form, ink, clips, order)?;
        }
        if let Some((width, ink)) = &edge {
            let cut = site.cut().any();
            let area = if cut { site.whole } else { site.seen };
            let at = middle(area);
            // A border that is cut off is open where it was, and keeps its corners.
            let outline = if cut {
                Outline::Whole
            } else {
                Outline::Frame(corners)
            };
            let clips = self.clips(site, at, outline);
            let form = Form::frame(size(area), corners, *width, thickness + height::BORDER);
            let order = self.order(below, 1);
            self.want_solid(site, (at, below.height), form, ink, clips, order)?;
        }
        let last = self.order(below, u16::from(edge.is_some())).level;
        self.stack
            .place(&covers, Top::after(last, below.height + thickness));
        if let Some((width, _)) = &edge {
            // It rises above the rest, but only where it is.
            let sides = edges(site.whole, *width);
            let sides = sides.map(|side| overlap(side, site.seen));
            let sides: Vec<Area> = sides.into_iter().flatten().collect();
            let top = below.height + thickness + height::BORDER;
            self.stack.place(&sides, Top::after(last, top));
        }
        Ok(true)
    }

    fn show_mask(
        &mut self,
        site: Site,
        mask: &MaskImage,
        paint: RecordedPaint,
        blend: MaskBlend,
        (turn, rise): (QuarterTurn, Rise),
    ) -> Result<bool, SolidError> {
        let Some(ink) = Ink::new(self.scene, paint) else {
            return Ok(false);
        };
        let look = Look {
            contrast: ink
                .main_color()
                .map_or(0.0, |color| blend.contrast_factor(color)),
            ink,
            turn,
            rise,
        };
        let image = self.shown.masks.find(
            mask.content_key(),
            |known| known == mask,
            || {
                let image = self.stores.images.add(coverage_image(mask));
                Ok::<_, SolidError>((mask.clone(), image))
            },
        )?;
        self.show_picture(site, PictureKey::Coverage(image.id()), &look, image)
    }

    /// Shows the coverage of a vector, as text already is.
    fn show_vector(
        &mut self,
        site: Site,
        place: VectorPlace,
        paint: RecordedPaint,
    ) -> Result<bool, SolidError> {
        let Some(vector) = self.scene.vector(place.vector) else {
            return Ok(false);
        };
        let viewport = self.scene.viewport();
        let key = VectorKey {
            content: vector.content_key(),
            origin: [place.origin.x(), place.origin.y()].map(f32::to_bits),
            scale: place.scale.to_bits(),
            clip: place.clip.map(|clip| clip.values().map(f32::to_bits)),
            viewport: (
                [viewport.width(), viewport.height()].map(f32::to_bits),
                viewport.scale().to_bits(),
            ),
        };
        let covered = self.shown.vectors.find(
            key,
            |known| known == vector,
            || Ok::<_, SolidError>((vector.clone(), cover(self.scene, vector, place)?)),
        )?;
        let Some(covered) = covered else {
            return Ok(true);
        };
        let site = Site {
            whole: covered.area,
            seen: self.clipped(covered.area, place.clip)?,
            ..site
        };
        let place = (covered.turn, Rise::Surface);
        self.show_mask(site, &covered.mask, paint, covered.blend, place)
    }

    /// Shows a shadow with the color of a light.
    fn show_glow(
        &mut self,
        site: Site,
        command: &DrawCommand,
        color: Color,
    ) -> Result<bool, SolidError> {
        let DrawCommand::DrawShadow {
            caster,
            shadow,
            clip,
            ..
        } = *command
        else {
            return Ok(false);
        };
        let viewport = self.scene.viewport();
        let glow = Glow {
            caster,
            shadow,
            clip,
            viewport,
            source: match caster {
                ShadowCaster::Mask { mask, .. } => self.scene.mask(mask).map(Source::Mask),
                ShadowCaster::Vector { vector, .. } => {
                    self.scene.vector(vector).map(Source::Vector)
                }
                _ => None,
            },
        };
        let known = self.shown.glows.find(
            site.whole.map(f32::to_bits),
            |known| known.is(&glow),
            || Ok::<_, SolidError>((glow.keep(), glow.cover()?)),
        )?;
        let Some(glow) = known else {
            return Ok(true);
        };
        let site = Site {
            whole: glow.area,
            seen: self.clipped(glow.area, clip)?,
            ..site
        };
        let place = (glow.turn, Rise::Glow);
        self.show_mask(site, &glow.mask, Paint::Solid(color), glow.blend, place)
    }

    fn show_picture(
        &mut self,
        site: Site,
        key: PictureKey,
        look: &Look,
        image: Handle<Image>,
    ) -> Result<bool, SolidError> {
        let ([x, y, width, height], seen) = (site.whole, site.seen);
        if seen[2] <= 0.0 || seen[3] <= 0.0 || look.ink.is_invisible() {
            return Ok(true);
        }
        let part = [
            (seen[0] - x) / width,
            (seen[1] - y) / height,
            (seen[0] + seen[2] - x) / width,
            (seen[1] + seen[3] - y) / height,
        ];
        let at = middle(seen);
        let clips = self.clips(site, at, Outline::Straight);
        let below = self.below(site, &[seen]);
        let order = self.order(below, 0);
        let ramp = self.ramp(&look.ink)?;
        let material = MaterialKey::new(&look.ink, ramp.as_ref(), site.opacity, at, clips, order)
            .with_picture(key, look.contrast, order);
        self.keep(material, Some(image), ramp);
        let z = below.height + height::PICTURE;
        self.want(
            site,
            (at, z),
            Form::picture(size(seen), part, look.turn),
            material,
            look.rise,
        );
        let top = match look.rise {
            Rise::Surface => z,
            Rise::Glow => below.height,
        };
        self.stack.place(&[seen], Top::after(order.level, top));
        Ok(true)
    }

    fn want_solid(
        &mut self,
        site: Site,
        place: (Vec2, f32),
        form: Form,
        ink: &Ink,
        clips: Clips,
        order: Order,
    ) -> Result<(), SolidError> {
        let ramp = self.ramp(ink)?;
        let material = MaterialKey::new(ink, ramp.as_ref(), site.opacity, place.0, clips, order);
        self.keep(material, None, ramp);
        self.want(site, place, form, material, Rise::Surface);
        Ok(())
    }

    /// The colors of a gradient.
    fn ramp(&mut self, ink: &Ink) -> Result<Option<Handle<Image>>, SolidError> {
        let Some(shade) = ink.shade() else {
            return Ok(None);
        };
        let ramp = self.shown.ramps.find(
            shade.ramp_key(),
            |known| known.same_ramp(shade),
            || {
                let image = self.stores.images.add(shade.ramp()?);
                Ok::<_, SolidError>((shade.clone(), image))
            },
        )?;
        Ok(Some(ramp))
    }

    fn keep(
        &mut self,
        key: MaterialKey,
        picture: Option<Handle<Image>>,
        ramp: Option<Handle<Image>>,
    ) {
        let materials = &mut self.stores.materials;
        let built = self.shown.materials.entry(key);
        built.or_insert_with(|| materials.add(key.build(picture, ramp)));
    }

    fn want(
        &mut self,
        site: Site,
        (at, z): (Vec2, f32),
        mesh: Form,
        material: MaterialKey,
        rise: Rise,
    ) {
        let meshes = &mut self.stores.meshes;
        let built = self.shown.meshes.entry(mesh);
        built.or_insert_with(|| meshes.add(form::build(mesh)));
        let [x, y, ..] = site.owner.map_or([0.0; 4], |owner| owner.area);
        self.wanted.push(Wanted {
            owner: site.owner.map(|owner| owner.id),
            mesh,
            material,
            at: Vec3::new(at.x - x, y - at.y, z),
            rise,
            seen: {
                let [left, top, width, height] = site.seen;
                [left - x, top - y, width, height]
            },
        });
    }
}

/// What a mesh does itself about the clips around it.
enum Outline<'a> {
    /// Nothing.
    Whole,
    /// It ends at the straight ones.
    Straight,
    /// It ends at the straight ones, and a corner in the corner of a rounded one
    /// takes its shape, so that there is a wall there.
    Plate(&'a mut Corners),
    /// The same, but a clip leaves it open, so it only ends with the corners that
    /// it has.
    Frame(Corners),
}

/// How a picture is shown.
struct Look {
    ink: Ink,
    contrast: f32,
    turn: QuarterTurn,
    rise: Rise,
}

/// How solid something is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Rise {
    /// Things lie on it, and a ray hits it.
    Surface,
    /// Things stand in the middle of it, and a ray goes through it.
    Glow,
}

/// Whether a shadow is light that shines on what is around it. Others are left to
/// the lights of the scene.
fn glows(color: Color) -> bool {
    const DARK: f32 = 0.03;
    let [red, green, blue, alpha] = color.channels();
    alpha > 0.0 && red.max(green).max(blue) > DARK
}

fn overlap([x, y, width, height]: Area, other: Area) -> Option<Area> {
    let (left, top) = (x.max(other[0]), y.max(other[1]));
    let right = (x + width).min(other[0] + other[2]);
    let bottom = (y + height).min(other[1] + other[3]);
    (right > left && bottom > top).then_some([left, top, right - left, bottom - top])
}

/// The box of a layer's clip.
fn inside(clip: LayerClip) -> Area {
    inset_area(clip.rect().values(), clip.inset().get())
}

fn inset_area([x, y, width, height]: Area, inset: f32) -> Area {
    [
        x + inset,
        y + inset,
        (width - inset * 2.0).max(0.0),
        (height - inset * 2.0).max(0.0),
    ]
}

#[derive(Clone, Copy)]
struct VectorPlace {
    vector: VectorId,
    origin: pert_ui_scene::Point,
    scale: f32,
    clip: Option<Rect>,
}

/// Finds what `vector` covers and how much, like the renderers of `pert-ui` do.
fn cover(
    scene: &DisplayList,
    vector: &VectorGeometry,
    place: VectorPlace,
) -> Result<Option<Covered>, SolidError> {
    let mut alone = DisplayList::new(scene.viewport(), Color::WHITE);
    let vector = alone.intern_vector(vector);
    alone.push(DrawCommand::DrawVector {
        vector,
        origin: place.origin,
        scale: place.scale,
        paint: Paint::Solid(Color::WHITE),
        clip: place.clip,
    });
    glow::cover(&alone)
}
