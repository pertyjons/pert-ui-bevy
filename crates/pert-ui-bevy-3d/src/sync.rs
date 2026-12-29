//! Brings the entities in step with the scene, and changes only what differs.

use crate::{
    SolidCanvas, SolidDiagnostics, SolidError, SolidLayout, SolidStats, SolidUi, SolidWidget,
    form::{self, Corners, CutSides, Form, MeshKey},
    ink::{Ink, MaterialKey, PictureKey, Stores, color_image, coverage_image},
    stack::{Area, Stack, edges},
    tree::{ComponentId, Node, Tree, extent},
};
use bevy_asset::Handle;
use bevy_camera::visibility::Visibility;
use bevy_ecs::{
    component::Component,
    entity::Entity,
    hierarchy::ChildOf,
    name::Name,
    query::With,
    resource::Resource,
    system::{Commands, NonSendMut, Query, Res, ResMut, Single, SystemParam},
};
use bevy_image::Image;
use bevy_math::{Vec2, Vec3};
use bevy_mesh::{Mesh, Mesh3d};
use bevy_pbr::{MeshMaterial3d, StandardMaterial};
use bevy_platform::collections::{HashMap, HashSet};
use bevy_transform::components::Transform;
use pert_ui::SemanticRole;
use pert_ui_bevy::FrameRevision;
use pert_ui_scene::{
    Border, Color, DisplayList, DrawCommand, MaskBlend, MaskImage, Paint, QuarterTurn,
    RecordedPaint, Rect, ShapeGeometry, VectorGeometry, VectorId, VectorRasterizer,
};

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

/// A mesh of the interface, which the pointer can hit.
#[derive(Clone, Copy, Component, Debug)]
pub(crate) struct SolidPiece {
    /// The component it belongs to, or the canvas.
    pub(crate) parent: Entity,
}

/// A command among those of its component, in drawing order.
type PieceId = (Option<ComponentId>, u32);

struct Piece {
    entity: Entity,
    mesh: MeshKey,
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
}

/// The entities in the scene and the assets they use.
#[derive(Default, Resource)]
pub(crate) struct Shown {
    view: Option<View>,
    widgets: HashMap<ComponentId, Widget>,
    pieces: HashMap<PieceId, Piece>,
    meshes: HashMap<MeshKey, Handle<Mesh>>,
    materials: HashMap<MaterialKey, Handle<StandardMaterial>>,
    vectors: HashMap<VectorKey, Vec<Covered>>,
}

/// The coverage of a vector.
struct Covered {
    vector: VectorGeometry,
    /// `None` if nothing of it shows.
    mask: Option<(Area, MaskImage)>,
    /// Whether the scene being built has it.
    used: bool,
}

/// Something to show.
struct Wanted {
    owner: Option<ComponentId>,
    mesh: MeshKey,
    material: MaterialKey,
    /// From the upper left corner of the owner, with y up.
    at: Vec3,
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
    canvas: Option<Single<Entity, With<SolidCanvas>>>,
    layout: Res<SolidLayout>,
    mut shown: ResMut<Shown>,
    mut stores: Stores,
    mut report: Report,
    mut entities: Entities,
) {
    let (Some(mut ui), Some(canvas)) = (ui, canvas) else {
        return;
    };
    if let Err(error) = ui.host_mut().tick_now() {
        report.diagnostics.record(&error.into());
    }
    let Some(frame) = ui.host().latest_frame().cloned() else {
        return;
    };
    let view = View {
        canvas: *canvas,
        revision: frame.revision(),
        spread: layout.spread(),
    };
    if shown.view == Some(view) {
        return;
    }
    if shown.view.is_some_and(|old| old.canvas != view.canvas) {
        shown.clear(&mut entities.commands);
    }
    // Also after an error, or every update would report it again.
    shown.view = Some(view);

    let tree = Tree::read(ui.host().runtime());
    let mut builder = Builder {
        scene: frame.scene(),
        tree: &tree,
        spread: view.spread,
        stores: &mut stores,
        stack: Stack::default(),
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
    shown.vectors.retain(|_, same_path| {
        same_path.retain_mut(|covered| std::mem::take(&mut covered.used));
        !same_path.is_empty()
    });
    *report.stats = latest;
    ui.tree = tree;
}

impl Shown {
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
                    commands.entity(piece.entity).insert(look);
                    (piece.mesh, piece.material) = (want.mesh, want.material);
                    stats.reshaped += 1;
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
            let entity = commands.spawn((look, place, SolidPiece { parent }, ChildOf(parent)));
            let piece = Piece {
                entity: entity.id(),
                mesh: want.mesh,
                material: want.material,
                at: want.at,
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
        let meshes: HashSet<MeshKey> = wanted.iter().map(|want| want.mesh).collect();
        self.meshes.retain(|key, _| meshes.contains(key));
        let materials: HashSet<MaterialKey> = wanted.iter().map(|want| want.material).collect();
        self.materials.retain(|key, _| materials.contains(key));
    }
}

/// What the coverage of a vector depends on, as bits, except whether its path is
/// filled or drawn as a line.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct VectorKey {
    content: u64,
    origin: [u32; 2],
    scale: u32,
    clip: Option<[u32; 4]>,
}

/// Turns the commands of a scene into meshes and places.
struct Builder<'a, 'w> {
    scene: &'a DisplayList,
    tree: &'a Tree,
    spread: f32,
    shown: &'a mut Shown,
    stores: &'a mut Stores<'w>,
    stack: Stack,
    wanted: Vec<Wanted>,
    unsupported: usize,
}

/// Where a command draws.
#[derive(Clone, Copy)]
struct Site<'a> {
    owner: Option<&'a Node>,
    opacity: f32,
    /// Before it is clipped.
    whole: Area,
    /// What the clip leaves.
    seen: Area,
}

impl Site<'_> {
    fn middle(&self) -> Vec2 {
        let [x, y, width, height] = self.seen;
        Vec2::new(x + width / 2.0, y + height / 2.0)
    }

    const fn size(&self) -> Vec2 {
        Vec2::new(self.seen[2], self.seen[3])
    }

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

impl Builder<'_, '_> {
    /// Shows what it can, and returns the first error.
    fn build(&mut self) -> Result<(), SolidError> {
        let mut result = Ok(());
        let mut opacity = vec![1.0];
        for command in self.scene.commands() {
            let current = opacity.last().copied().unwrap_or(1.0);
            match command {
                DrawCommand::PushLayer {
                    clip, opacity: own, ..
                } => {
                    self.unsupported += usize::from(clip.is_some());
                    opacity.push(current * own.get());
                }
                DrawCommand::PopLayer => {
                    opacity.pop();
                }
                // The lights of the scene cast them.
                DrawCommand::DrawShadow { .. }
                | DrawCommand::DrawMask {
                    blend: MaskBlend::Squared,
                    ..
                } => {}
                command => {
                    if let Err(error) = self.show(command, current)
                        && result.is_ok()
                    {
                        result = Err(error);
                    }
                }
            }
        }
        result
    }

    fn show(&mut self, command: &DrawCommand, opacity: f32) -> Result<(), SolidError> {
        let Some((whole, clip)) = extent(self.scene, command) else {
            self.unsupported += 1;
            return Ok(());
        };
        let site = Site {
            owner: self.tree.owner(self.scene, command),
            opacity,
            whole,
            seen: clipped(whole, clip)?,
        };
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
                mask, paint, turn, ..
            } => {
                let mask = self.scene.mask(mask);
                mask.and_then(|mask| self.show_mask(site, mask, paint, turn))
            }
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
                return self.show_vector(site, place, paint);
            }
            DrawCommand::DrawImage {
                image, tint, turn, ..
            } => self.scene.image(image).and_then(|source| {
                let key = PictureKey::Color(source.content_key());
                let make = || color_image(source);
                self.show_picture(site, key, tint.channels(), turn, make)
            }),
            _ => None,
        };
        if shown.is_none() {
            self.unsupported += 1;
        }
        Ok(())
    }

    /// The height that something at `site` which covers `areas` lies at.
    fn below(&self, site: Site, areas: &[Area]) -> f32 {
        let surfaces = site.owner.map_or(0, |owner| owner.surfaces);
        let floor = f32::from(surfaces) * height::SURFACE;
        self.stack.below(areas, floor) + self.spread
    }

    /// These return `None` for what this crate does not know how to show.
    fn show_shape(
        &mut self,
        site: Site,
        geometry: ShapeGeometry,
        fill: Option<RecordedPaint>,
        border: Option<Border>,
    ) -> Option<()> {
        match geometry {
            ShapeGeometry::Rect { shape, .. } => {
                self.show_box(site, Corners::new(shape, site.cut()), fill, border)
            }
            ShapeGeometry::InsetRect { shape, inset, .. } => {
                let [x, y, width, height] = site.seen;
                let inset = inset.get();
                let site = Site {
                    seen: [
                        x + inset,
                        y + inset,
                        (width - inset * 2.0).max(0.0),
                        (height - inset * 2.0).max(0.0),
                    ],
                    ..site
                };
                self.show_box(site, Corners::new(shape, CutSides::default()), fill, border)
            }
            ShapeGeometry::Arc(arc) => {
                let center = Vec2::new(arc.center().x(), arc.center().y());
                let ink = Ink::new(self.scene, fill?, center)?;
                let width = arc.width().get();
                let form = Form::Tube {
                    radius: form::Step::new(arc.radius().get()),
                    start: form::Step::new(arc.start_degrees()),
                    sweep: form::Step::new(arc.sweep_degrees()),
                    width: form::Step::new(width),
                };
                let z = self.below(site, &[site.seen]);
                self.want_solid(site, center, z, form, &ink);
                self.stack.place(&[site.seen], z + width / 2.0);
                Some(())
            }
            ShapeGeometry::Triangle(triangle) => {
                let middle = site.middle();
                let ink = Ink::new(self.scene, fill?, middle)?;
                let corners = triangle.vertices();
                let corners = corners.map(|p| Vec2::new(p.x() - middle.x, middle.y - p.y()));
                let z = self.below(site, &[site.seen]);
                let form = Form::prism(corners, height::TRIANGLE);
                self.want_solid(site, middle, z, form, &ink);
                self.stack.place(&[site.seen], z + height::TRIANGLE);
                Some(())
            }
            _ => None,
        }
    }

    fn show_box(
        &mut self,
        site: Site,
        corners: Corners,
        fill: Option<RecordedPaint>,
        border: Option<Border>,
    ) -> Option<()> {
        if site.seen[2] <= 0.0 || site.seen[3] <= 0.0 {
            return Some(());
        }
        let middle = site.middle();
        let ink = |paint| Ink::new(self.scene, paint, middle);
        let fill = fill.map(|paint| ink(paint).ok_or(())).transpose().ok()?;
        let edge = match border {
            Some(border) => Some((border.width().get(), ink(border.paint())?)),
            None => None,
        };
        let fill = fill.filter(|ink| !ink.is_invisible());
        let edge = edge.filter(|(width, ink)| *width > 0.0 && !ink.is_invisible());
        // A border alone is often drawn after what it surrounds.
        let covers = match (&fill, &edge) {
            (None, None) => return Some(()),
            (None, Some((width, _))) => edges(site.seen, *width).to_vec(),
            (Some(_), _) => vec![site.seen],
        };
        let z = self.below(site, &covers);
        let thickness = site.thickness();
        if let Some(ink) = &fill {
            let inset = edge.as_ref().map_or(0.0, |(width, _)| width * 0.5);
            let form = Form::plate(site.size(), corners, inset, thickness);
            self.want_solid(site, middle, z, form, ink);
        }
        if let Some((width, ink)) = &edge {
            let form = Form::frame(site.size(), corners, *width, thickness + height::BORDER);
            self.want_solid(site, middle, z, form, ink);
        }
        self.stack.place(&covers, z + thickness);
        Some(())
    }

    fn show_mask(
        &mut self,
        site: Site,
        mask: &MaskImage,
        paint: RecordedPaint,
        turn: QuarterTurn,
    ) -> Option<()> {
        let ink = Ink::new(self.scene, paint, site.middle())?;
        let key = PictureKey::Coverage(mask.content_key());
        self.show_picture(site, key, ink.flat(), turn, || coverage_image(mask))
    }

    /// Shows the coverage of a vector, as text already is.
    fn show_vector(
        &mut self,
        site: Site,
        place: VectorPlace,
        paint: RecordedPaint,
    ) -> Result<(), SolidError> {
        let Some(vector) = self.scene.vector(place.vector) else {
            self.unsupported += 1;
            return Ok(());
        };
        let key = VectorKey {
            content: vector.content_key(),
            origin: [place.origin.x(), place.origin.y()].map(f32::to_bits),
            scale: place.scale.to_bits(),
            clip: place.clip.map(|clip| clip.values().map(f32::to_bits)),
        };
        let same_path = self.shown.vectors.entry(key).or_default();
        let known = same_path.iter_mut().find(|known| known.vector == *vector);
        let covered = if let Some(known) = known {
            known.used = true;
            known.mask.clone()
        } else {
            let mask = cover(self.scene, vector, place)?;
            same_path.push(Covered {
                vector: vector.clone(),
                mask: mask.clone(),
                used: true,
            });
            mask
        };
        let Some((whole, mask)) = covered else {
            return Ok(());
        };
        let site = Site {
            whole,
            seen: clipped(whole, place.clip)?,
            ..site
        };
        let shown = self.show_mask(site, &mask, paint, QuarterTurn::None);
        self.unsupported += usize::from(shown.is_none());
        Ok(())
    }

    fn show_picture(
        &mut self,
        site: Site,
        key: PictureKey,
        tint: [f32; 4],
        turn: QuarterTurn,
        make: impl FnOnce() -> Image,
    ) -> Option<()> {
        let ([x, y, width, height], seen) = (site.whole, site.seen);
        if seen[2] <= 0.0 || seen[3] <= 0.0 || tint[3] <= 0.0 {
            return Some(());
        }
        let part = [
            (seen[0] - x) / width,
            (seen[1] - y) / height,
            (seen[0] + seen[2] - x) / width,
            (seen[1] + seen[3] - y) / height,
        ];
        let material = MaterialKey::picture(key, tint, site.opacity);
        if !self.shown.materials.contains_key(&material) {
            let image = self.stores.images.add(make());
            let handle = self.stores.materials.add(material.build(Some(image)));
            self.shown.materials.insert(material, handle);
        }
        let mesh = MeshKey {
            form: Form::picture(site.size(), part, turn),
            shade: None,
        };
        let meshes = &mut self.stores.meshes;
        let built = self.shown.meshes.entry(mesh);
        built.or_insert_with(|| meshes.add(form::build(mesh.form, None)));
        let z = self.below(site, &[seen]) + height::PICTURE;
        self.want(site, site.middle(), z, mesh, material);
        self.stack.place(&[seen], z);
        Some(())
    }

    fn want_solid(&mut self, site: Site, at: Vec2, z: f32, form: Form, ink: &Ink) {
        if ink.is_invisible() {
            return;
        }
        let shade = ink.shade();
        let mesh = MeshKey {
            form,
            shade: shade.map(crate::ink::Shade::key),
        };
        let material = MaterialKey::solid(ink, site.opacity);
        let (meshes, materials) = (&mut self.stores.meshes, &mut self.stores.materials);
        let built = self.shown.meshes.entry(mesh);
        built.or_insert_with(|| meshes.add(form::build(form, shade)));
        let mixed = self.shown.materials.entry(material);
        mixed.or_insert_with(|| materials.add(material.build(None)));
        self.want(site, at, z, mesh, material);
    }

    fn want(&mut self, site: Site, at: Vec2, z: f32, mesh: MeshKey, material: MaterialKey) {
        let [x, y, ..] = site.owner.map_or([0.0; 4], |owner| owner.area);
        self.wanted.push(Wanted {
            owner: site.owner.map(|owner| owner.id),
            mesh,
            material,
            at: Vec3::new(at.x - x, y - at.y, z),
        });
    }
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
) -> Result<Option<(Area, MaskImage)>, SolidError> {
    let mut alone = DisplayList::new(scene.viewport(), Color::WHITE);
    let vector = alone.intern_vector(vector);
    alone.push(DrawCommand::DrawVector {
        vector,
        origin: place.origin,
        scale: place.scale,
        paint: Paint::Solid(Color::WHITE),
        clip: place.clip,
    });
    let covered = VectorRasterizer::default().prepare(&alone)?;
    let [DrawCommand::DrawMask { rect, mask, .. }] = covered.commands() else {
        return Ok(None);
    };
    let mask = covered.mask(*mask);
    Ok(mask.map(|mask| (rect.values(), mask.clone())))
}

fn clipped(area: Area, clip: Option<Rect>) -> Result<Area, SolidError> {
    let [x, y, width, height] = area;
    let area = Rect::new(x, y, width, height)?;
    Ok(clip.map_or(area, |clip| area.intersection(clip)).values())
}
