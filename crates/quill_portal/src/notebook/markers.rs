//! Editor-only annotations in ordinary publication text. No desktop pins,
//! link permissions or uploaded image identifiers enter a marker.
use super::editor::selected;
use super::*;
use quill_design::Glyph;
use quill_design::journal::{location, map_annotations, place_marker, remove_marker};

impl App {
    fn marker_cover(&self) -> Option<Node> {
        if self.modal != "n:edit"
            || self.campaign_paused()
            || selected(self, "n:remove-cover")
            || !(self.get("n:kind") == "handout"
                || self.get("n:kind") == "knowledge" && location(self.get("n:category")))
        {
            return None;
        }
        let old = self.anchored();
        if self.notebook.anchor.base > 0 && !old.is_some_and(|m| self.owned_note(m)) {
            return None;
        }
        let png = self.get("n:cover");
        if !png.is_empty() {
            Some(text("img", self.get("n:title")).value(format!("data:image/png;base64,{png}")))
        } else {
            old.filter(|m| m["has_image"] == true)
                .map(|m| self.note_image(m, None))
        }
    }

    pub(super) fn marker_controls(&self, form: &mut Vec<Node>) {
        let Some(image) = self.marker_cover() else {
            return;
        };
        let expanded = selected(self, "n:markers");
        form.push(
            command("Map markers", "n:markers")
                .glyph(Glyph::Pin.path())
                .checked(expanded),
        );
        if !expanded {
            return;
        }
        if image.kind != "img" {
            form.push(image);
            return;
        }
        let body = self.get("n:text");
        let mut layers = vec![image];
        let mut controls = vec![];
        for (i, point) in map_annotations(body).enumerate() {
            let number = format!("M{}", i + 1);
            let mut pin = text("span", &number).class("atlas-note").hint(point.label);
            pin.atlas_position = Some((point.x, point.y));
            layers.push(pin);
            controls.push(group(
                "row marker-row",
                vec![
                    text("small", format!("{number} · {}", point.label)),
                    tool_icon("Remove marker", format!("n:unpin:{i}"), Glyph::Remove).hint(
                        format!(
                            "{} · {number} · {}",
                            self.message("Remove marker"),
                            point.label
                        ),
                    ),
                ],
            ));
        }
        let pos = self.get("n:point");
        if let Some(cursor) = place_marker("", pos, "+")
            && let Some(point) = map_annotations(&cursor).next()
        {
            let mut pin = text("span", "+").class("atlas-note cursor");
            pin.atlas_position = Some((point.x, point.y));
            layers.push(pin);
        }
        let picture = group("atlas-window", vec![group("atlas-cover", layers)]);
        let entry = row(vec![
            labelled(
                "Position (%)",
                field("textinput", "n:point", pos)
                    .class("atlas-position")
                    .hint("50,50"),
            ),
            labelled(
                "Map label",
                field("textinput", "n:map-label", self.get("n:map-label")),
            ),
            command("Place marker", "n:pin").glyph(Glyph::Pin.path()),
        ]);
        let mut panel = vec![
            caption(
                "small",
                "Choose a spot on the map or enter percentages from the left and top. Labels are visible to all readers.",
            ),
            picture,
            entry,
        ];
        panel.extend(controls);
        form.push(group("atlas-editor", panel));
    }

    pub(super) fn marker_action(&mut self, op: &str, id: &str) {
        let Some(image) = self.marker_cover() else {
            return;
        };
        if op == "markers" {
            self.set("n:markers", !selected(self, "n:markers"));
            return;
        }
        if image.kind != "img" || !selected(self, "n:markers") {
            return;
        }
        let body = self.get("n:text");
        let next = if op == "pin" {
            place_marker(body, self.get("n:point"), self.get("n:map-label"))
        } else {
            id.parse().ok().and_then(|i| remove_marker(body, i))
        };
        if let Some(next) = next {
            self.set("n:text", next);
            if op == "pin" {
                self.set("n:map-label", "");
                self.set("n:point", "");
            }
        } else {
            self.notice="Check the coordinates (0–100), label (1–80 characters), code fences and 32-marker limit.".into();
        }
    }
}
