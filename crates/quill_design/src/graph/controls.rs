//! Graph commands and presentation shared by GPUI and the browser.
//! Only hosts know which entries and link metadata are available.
use crate::knowledge::Direction;
use serde::{Deserialize, Serialize};

/// Private edge labels. Preserve the names used by existing desktop books.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    /// Membership of a group.
    MemberOf,
    /// Leadership of a group.
    Leads,
    /// Ownership.
    Owns,
    /// Appearance in another entry.
    AppearsIn,
    /// Subject of an investigation.
    Investigates,
    /// Prerequisite.
    DependsOn,
    /// Generic link, also used for unknown legacy labels.
    #[default]
    #[serde(other)]
    Link,
}

impl Relation {
    /// Presentation order in the editor and filters.
    pub const ALL: [Self; 7] = [
        Self::Link,
        Self::MemberOf,
        Self::Leads,
        Self::Owns,
        Self::AppearsIn,
        Self::Investigates,
        Self::DependsOn,
    ];

    /// Message key for translation by the host.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Link => "Link",
            Self::MemberOf => "Member of",
            Self::Leads => "Leads",
            Self::Owns => "Owns",
            Self::AppearsIn => "Appears in",
            Self::Investigates => "Investigates",
            Self::DependsOn => "Depends on",
        }
    }
}

/// Portable view settings. Field names and defaults are also the on-disk
/// desktop bookmark and layout contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphView {
    /// Which side of a link to traverse.
    pub direction: Direction,
    /// Selected private relationship type. Generic hosts leave this unset.
    pub relation: Option<Relation>,
    /// Show a second ring when outside Layers.
    pub expanded: bool,
    /// Layer depth. Zero selects the radial view.
    pub layers: u8,
    /// Relative zoom step in Layers.
    pub zoom: i8,
}

const MAX_DEPTH: u8 = 8;
const MIN_ZOOM: i8 = -1;
const MAX_ZOOM: i8 = 3;

impl GraphView {
    /// Clamp legacy bookmarks when reading them, preserving their stored keys.
    pub fn depth(self) -> usize {
        usize::from(self.layers.min(MAX_DEPTH))
    }

    /// Horizontal scaling for columns.
    pub fn scale(self) -> f32 {
        1. + f32::from(self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)) * 0.15
    }

    /// Label for the inspector and saved views.
    pub fn zoom_label(self) -> String {
        format!("{:.0}%", self.scale() * 100.)
    }

    /// Maximum immediate neighbours per page.
    pub fn limit(self) -> usize {
        if self.layers > 0 {
            12
        } else if self.expanded {
            4
        } else {
            8
        }
    }

    /// Whether to traverse links pointing towards the centre.
    pub fn inbound(self) -> bool {
        self.direction.inbound()
    }

    /// Whether to traverse links pointing away from the centre.
    pub fn outbound(self) -> bool {
        self.direction.outbound()
    }

    /// Whether the layer layout should rank directed prerequisites.
    pub fn dependencies(self) -> bool {
        self.relation == Some(Relation::DependsOn) && self.direction != Direction::Both
    }
}

/// Inspectable graph actions. Layout and edge filters change the neighbourhood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphAction {
    /// Toggle the second ring.
    TwoHops,
    /// Toggle bounded depth traversal.
    Layers,
    /// Toggle the compact radial projection.
    Fit,
    /// Toggle relationship choices.
    Relationships,
    /// Restrict link traversal.
    Direction(Direction),
    /// Only available when the host provides explicit typed links.
    Relation(Option<Relation>),
    /// Decrease traversal depth.
    Fewer,
    /// Increase traversal depth.
    Deeper,
    /// Shrink columns.
    ZoomOut,
    /// Enlarge columns.
    ZoomIn,
}

impl GraphAction {
    /// Direction choices in display order.
    pub const DIRECTIONS: [Self; 3] = [
        Self::Direction(Direction::Both),
        Self::Direction(Direction::Incoming),
        Self::Direction(Direction::Outgoing),
    ];

    /// Message key, including accessible names for glyph-only buttons.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::TwoHops => "Two hops",
            Self::Layers => "Layers",
            Self::Fit => "Fit diagram",
            Self::Relationships => "Relationships",
            Self::Direction(Direction::Both) => "Both directions",
            Self::Direction(Direction::Incoming) => "Incoming",
            Self::Direction(Direction::Outgoing) => "Outgoing",
            Self::Relation(None) => "All",
            Self::Relation(Some(kind)) => kind.label_key(),
            Self::Fewer => "Fewer layers",
            Self::Deeper => "More layers",
            Self::ZoomOut => "Zoom out",
            Self::ZoomIn => "Zoom in",
        }
    }

    /// Display text before localisation.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Fewer | Self::ZoomOut => "−",
            Self::Deeper | Self::ZoomIn => "+",
            _ => self.label_key(),
        }
    }
}

/// Transient inspector state, independent of automatic fit heuristics and storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphInspector {
    /// View applied to the authorised set.
    pub view: GraphView,
    /// Effective radial fit after the host measures the viewport.
    pub compact: bool,
    /// Whether the direction and optional typed filters are open.
    pub relationships: bool,
}

impl GraphInspector {
    /// Restore a bookmark in a host whose links have no private relationship types.
    /// Never let stored values bypass the limits on interactive controls.
    #[must_use]
    pub fn untyped_bookmark(self) -> Self {
        self.bookmark(false)
    }

    /// Restore only controls supported by the current authorised catalogue.
    #[must_use]
    pub fn bookmark(mut self, typed: bool) -> Self {
        if !typed {
            self.view.relation = None;
        }
        self.view.layers = self.view.layers.min(MAX_DEPTH);
        self.view.expanded &= self.view.layers == 0;
        self.view.zoom = self.view.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self
    }

    /// Active visual state for toggles and choices.
    pub fn checked(self, action: GraphAction) -> bool {
        let view = self.view;
        match action {
            GraphAction::TwoHops => view.layers == 0 && view.expanded,
            GraphAction::Layers => view.layers > 0,
            GraphAction::Fit => view.layers == 0 && self.compact,
            GraphAction::Relationships => {
                self.relationships || view.direction != Direction::Both || view.relation.is_some()
            }
            GraphAction::Direction(direction) => view.direction == direction,
            GraphAction::Relation(relation) => view.relation == relation,
            _ => false,
        }
    }

    /// Bounds apply to programmatic actions as well as pointer and keyboard input.
    pub fn enabled(self, action: GraphAction) -> bool {
        let view = self.view;
        match action {
            GraphAction::Fit => view.layers == 0,
            GraphAction::Fewer => view.layers > 1,
            GraphAction::Deeper => (1..MAX_DEPTH).contains(&view.layers),
            GraphAction::ZoomOut => view.layers > 0 && view.zoom > MIN_ZOOM,
            GraphAction::ZoomIn => view.layers > 0 && view.zoom < MAX_ZOOM,
            _ => true,
        }
    }

    /// Apply an action. Both page numbers and item offsets use zero as their
    /// first page. Pure zoom and disclosure changes preserve the current page.
    pub fn apply(&mut self, action: GraphAction, page: &mut usize) {
        if !self.enabled(action) {
            return;
        }
        let view = &mut self.view;
        match action {
            GraphAction::TwoHops => {
                view.expanded = !view.expanded || view.layers > 0;
                view.layers = 0;
            }
            GraphAction::Layers => {
                view.layers = if view.layers == 0 { 4 } else { 0 };
                view.expanded = false;
            }
            GraphAction::Fit => {
                self.compact = !self.compact;
                return;
            }
            GraphAction::Relationships => {
                self.relationships = !self.relationships;
                return;
            }
            GraphAction::Direction(d) => view.direction = d,
            GraphAction::Relation(r) => view.relation = r,
            GraphAction::Fewer => {
                view.layers = view.layers.min(MAX_DEPTH) - 1;
                return;
            }
            GraphAction::Deeper => {
                view.layers += 1;
                return;
            }
            GraphAction::ZoomOut => {
                view.zoom = view.zoom.min(MAX_ZOOM) - 1;
                return;
            }
            GraphAction::ZoomIn => {
                view.zoom = view.zoom.max(MIN_ZOOM) + 1;
                return;
            }
        }
        *page = 0;
    }

    /// Localise the Layers key in the host and preserve the readout format.
    pub fn depth_label(self, translated_layers: &str) -> String {
        format!("{translated_layers} · {}", self.view.depth())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_bookmarks_retain_their_on_disk_shape_and_safe_display_bounds() {
        let legacy = serde_json::json!({
            "layers":255,"expanded":true,"direction":"Incoming","zoom":-128,"relation":"memberOf"
        });
        let view: GraphView = serde_json::from_value(legacy.clone()).expect("legacy view");
        assert_eq!(serde_json::to_value(view).expect("view"), legacy);
        assert_eq!(view.depth(), 8);
        assert_eq!(view.zoom_label(), "85%");
        assert_eq!(view.limit(), 12);
        assert_eq!(view.relation, Some(Relation::MemberOf));
        assert_eq!(
            serde_json::from_str::<GraphView>("{}").expect("empty"),
            GraphView::default()
        );
    }

    #[test]
    fn only_neighbourhood_changes_reset_paging() {
        let mut inspector = GraphInspector::default();
        let mut page = 5;
        inspector.apply(GraphAction::ZoomIn, &mut page);
        assert_eq!(inspector.view.zoom_label(), "100%");
        inspector.apply(GraphAction::Layers, &mut page);
        assert_eq!(page, 0);
        page = 1;
        for _ in 0..10 {
            inspector.apply(GraphAction::Deeper, &mut page);
            inspector.apply(GraphAction::ZoomIn, &mut page);
        }
        assert_eq!(page, 1);
        assert_eq!(inspector.view.depth(), 8);
        assert_eq!(inspector.view.zoom_label(), "145%");
        assert!(!inspector.enabled(GraphAction::Deeper));
        assert!(!inspector.enabled(GraphAction::ZoomIn));
        inspector.apply(GraphAction::TwoHops, &mut page);
        assert_eq!(page, 0);
        assert_eq!(inspector.view.limit(), 4);
        assert!(!inspector.checked(GraphAction::Layers));
        inspector.apply(GraphAction::Relation(Some(Relation::DependsOn)), &mut page);
        assert!(inspector.checked(GraphAction::Relationships));
        assert!(!inspector.view.dependencies());
        inspector.apply(GraphAction::Direction(Direction::Incoming), &mut page);
        assert!(inspector.view.dependencies());
    }
}
