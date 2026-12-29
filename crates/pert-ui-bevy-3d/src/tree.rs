//! The components of the interface, and which of them each command belongs to.

use crate::stack::Area;
use bevy_platform::collections::HashMap;
use pert_ui::{
    ComponentInspection, Detail, InspectValue, InspectionQuery, Runtime, Selector, SemanticRole,
};
use pert_ui_scene::{DisplayList, DrawCommand, Point, Rect, ShadowCaster, ShapeGeometry, VectorId};

/// One incarnation of a component. Never reused for another.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct ComponentId(u64);

impl ComponentId {
    pub(crate) const fn new(id: u64) -> Self {
        Self(id)
    }

    pub(crate) const fn get(self) -> u64 {
        self.0
    }
}

/// A component that has a place in the window.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub(crate) id: ComponentId,
    pub(crate) parent: Option<ComponentId>,
    pub(crate) area: Area,
    pub(crate) role: Option<SemanticRole>,
    pub(crate) key: String,
    /// Distance from the root.
    depth: usize,
    /// How many popups, menus and dialogs it is inside, itself included.
    pub(crate) surfaces: u8,
    /// The role of the nearest control around it, itself included.
    pub(crate) control: Option<SemanticRole>,
}

/// The components as the latest layout placed them.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
    places: HashMap<ComponentId, usize>,
    /// What all components are, also those without a place.
    kinds: HashMap<u64, Kind>,
}

/// What a component is. It says so slowly, so it is only asked when it is new, is
/// shown again or has another parent.
#[derive(Clone, Copy, Debug)]
struct Kind {
    visible: bool,
    parent: Option<u64>,
    role: Option<SemanticRole>,
    /// Whether it is a popup, a menu or a dialog.
    surface: bool,
}

impl Kind {
    fn new(component: &ComponentInspection) -> Self {
        let details = &component.details;
        // The runtime names the layer of a component above the others.
        let layer = details.properties.get("presentation_layer");
        Self {
            visible: component.visible,
            parent: component.presentation_parent,
            role: details.semantics.as_ref().map(|semantics| semantics.role),
            surface: matches!(layer, Some(InspectValue::Text(_))),
        }
    }

    fn holds_for(&self, component: &ComponentInspection) -> bool {
        (self.visible || !component.visible) && self.parent == component.presentation_parent
    }
}

impl Tree {
    /// Reads the components of the only window that a host has. `before` is what
    /// was read from the same host the last time.
    pub(crate) fn read(runtime: &Runtime, before: &Self) -> Self {
        let windows = runtime.query(&InspectionQuery::new().windows()).windows;
        let Some(window) = windows.iter().flatten().next() else {
            return Self::default();
        };
        let query = InspectionQuery::components(Selector::window(window.id));
        let found = runtime.query(&query.clone().detail(Detail::Geometry));
        let mut found = found.components;
        let known = |component: &ComponentInspection| {
            let kind = before.kinds.get(&component.id);
            kind.is_some_and(|kind| kind.holds_for(component))
        };
        let kinds: HashMap<u64, Kind> = if found.iter().all(known) {
            let kept = found.iter().filter_map(|component| {
                let kind = before.kinds.get(&component.id)?;
                let visible = component.visible;
                Some((component.id, Kind { visible, ..*kind }))
            });
            kept.collect()
        } else {
            found = runtime.query(&query.detail(Detail::Full)).components;
            let all = found.iter();
            all.map(|component| (component.id, Kind::new(component)))
                .collect()
        };
        let by_id: HashMap<u64, &ComponentInspection> = found
            .iter()
            .map(|component| (component.id, component))
            .collect();
        let nodes: Vec<Node> = found
            .iter()
            .filter_map(|component| Node::new(component, &by_id, &kinds))
            .collect();
        let places = nodes.iter().enumerate();
        Self {
            places: places.map(|(place, node)| (node.id, place)).collect(),
            nodes,
            kinds,
        }
    }

    pub(crate) fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub(crate) fn get(&self, id: ComponentId) -> Option<&Node> {
        self.nodes.get(*self.places.get(&id)?)
    }

    /// The smallest component around what `command` draws, or the deepest of
    /// those equally small.
    ///
    /// A scene does not say which component a command comes from. This finds the
    /// right one for all but about one in a hundred. The others end up in another
    /// component, but still in their right place.
    pub(crate) fn owner(&self, scene: &DisplayList, command: &DrawCommand) -> Option<&Node> {
        let mut area = extent(scene, command)?.0;
        if matches!(command, DrawCommand::DrawMask { .. }) {
            // Letters can reach outside their line, so look at their middle.
            let [x, y, width, height] = area;
            area = [
                x + width * 0.25,
                y + height * 0.4,
                width * 0.5,
                height * 0.2,
            ];
        }
        let size = |node: &Node| node.area[2] * node.area[3];
        self.nodes
            .iter()
            .filter(|node| surrounds(&node.area, &area))
            .min_by(|a, b| size(a).total_cmp(&size(b)).then(b.depth.cmp(&a.depth)))
    }
}

impl Node {
    fn new(
        component: &ComponentInspection,
        by_id: &HashMap<u64, &ComponentInspection>,
        kinds: &HashMap<u64, Kind>,
    ) -> Option<Self> {
        let kind = |component: &ComponentInspection| kinds.get(&component.id);
        let role = |component: &ComponentInspection| kind(component)?.role;
        let shown = |component: &ComponentInspection| {
            component
                .details
                .box_model
                .border_box
                .filter(|_| component.visible)
        };
        let area = shown(component)?;
        let around = || {
            std::iter::successors(Some(component), |inner| {
                by_id.get(&inner.presentation_parent?).copied()
            })
        };
        let surfaces = around()
            .filter(|component| kind(component).is_some_and(|kind| kind.surface))
            .count();
        let parent = around().skip(1).find(|outer| shown(outer).is_some());
        Some(Self {
            id: ComponentId(component.id),
            parent: parent.map(|parent| ComponentId(parent.id)),
            area,
            role: role(component),
            key: component.key.clone(),
            depth: around().count(),
            surfaces: u8::try_from(surfaces).unwrap_or(u8::MAX),
            control: around().filter_map(role).find(is_control),
        })
    }
}

const fn is_control(role: &SemanticRole) -> bool {
    matches!(
        role,
        SemanticRole::Button | SemanticRole::ComboBox | SemanticRole::Slider | SemanticRole::Switch
    )
}

fn surrounds(outer: &Area, inner: &Area) -> bool {
    /// A pixel for rounding.
    const SLACK: f32 = 1.01;
    let along = |i: usize| {
        outer[i] - SLACK <= inner[i] && outer[i] + outer[i + 2] + SLACK >= inner[i] + inner[i + 2]
    };
    along(0) && along(1)
}

/// The box around what `command` draws before it is clipped, and its clip.
/// `None` for layers, and for commands that this crate does not know.
pub(crate) fn extent(scene: &DisplayList, command: &DrawCommand) -> Option<(Area, Option<Rect>)> {
    let vector_area = |vector: VectorId, origin: Point, scale: f32| {
        let bounds = scene.vector(vector)?.path().bounds();
        Some([
            origin.x() + bounds.x() * scale,
            origin.y() + bounds.y() * scale,
            bounds.width() * scale,
            bounds.height() * scale,
        ])
    };
    Some(match *command {
        DrawCommand::DrawVector {
            vector,
            origin,
            scale,
            clip,
            ..
        } => (vector_area(vector, origin, scale)?, clip),
        DrawCommand::FillRect { rect, .. } => (rect.values(), None),
        DrawCommand::DrawMask { rect, clip, .. }
        | DrawCommand::DrawImage { rect, clip, .. }
        | DrawCommand::DrawExternalTexture { rect, clip, .. } => (rect.values(), clip),
        DrawCommand::DrawShape { geometry, clip, .. } => (shape_extent(geometry)?, clip),
        DrawCommand::DrawShadow { caster, clip, .. } => {
            let area = match caster {
                ShadowCaster::Shape { rect, .. }
                | ShadowCaster::InnerShape { rect, .. }
                | ShadowCaster::Mask { rect, .. } => rect.values(),
                ShadowCaster::Vector {
                    vector,
                    origin,
                    scale,
                    ..
                } => vector_area(vector, origin, scale)?,
                _ => return None,
            };
            (area, clip)
        }
        _ => return None,
    })
}

fn shape_extent(geometry: ShapeGeometry) -> Option<Area> {
    Some(match geometry {
        ShapeGeometry::Rect { rect, .. } | ShapeGeometry::InsetRect { rect, .. } => rect.values(),
        ShapeGeometry::Arc(arc) => {
            let reach = arc.radius().get() + arc.width().get() / 2.0;
            let center = arc.center();
            let size = reach * 2.0;
            [center.x() - reach, center.y() - reach, size, size]
        }
        ShapeGeometry::Triangle(triangle) => {
            let corners = triangle.vertices();
            let span = |along: [f32; 3]| {
                let low = along.into_iter().fold(f32::INFINITY, f32::min);
                let high = along.into_iter().fold(f32::NEG_INFINITY, f32::max);
                (low, high - low)
            };
            let (x, width) = span(corners.map(|corner| corner.x()));
            let (y, height) = span(corners.map(|corner| corner.y()));
            [x, y, width, height]
        }
        _ => return None,
    })
}
