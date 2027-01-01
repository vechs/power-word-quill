//! Artwork belongs to the campaign entry, never to an editable PF2e draft.
//! Only the approved transport effect may contain a temporary export URL.
use super::*;

const MIB: u64 = 1 << 20;
fn valid_png(png: &str) -> bool {
    let pad = png.len() - png.trim_end_matches('=').len();
    png.starts_with("iVBORw0KGgo")
        && png.len().is_multiple_of(4)
        && pad <= 2
        && png.len() / 4 * 3 - pad <= 2 << 20
        && png[..png.len() - pad]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

impl Wizard {
    pub(super) fn supports_art(&self) -> bool {
        self.data["artwork"] == true
            && self.data["system"] == "pf2e"
            && matches!(s(&self.selected()["draft"], "kind"), "item" | "monster")
            && self.selected()["id"].is_string()
    }

    pub(super) fn artwork_limit(&self) -> u64 {
        let key = if self.selected()["draft"]["kind"] == "monster" {
            "monster_upload_bytes"
        } else {
            "item_upload_bytes"
        };
        self.data[key].as_u64().unwrap_or(2 * MIB)
    }

    pub(super) fn attached(&self) -> bool {
        self.selected().get("artwork_sha256").is_some()
    }

    pub(super) fn review_art(&self, expected: &mut Value, data: &Value) -> bool {
        if !self.attached() {
            return data["draft"].get("artwork").is_none();
        }
        let art = &data["draft"]["artwork"];
        let hash = s(art, "sha256");
        if !self.supports_art()
            || self.paired_target().is_none()
            || data.get("approval").is_none()
            || !art.as_object().is_some_and(|o| o.len() == 2)
            || hash != s(self.selected(), "artwork_sha256")
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !s(art, "url").starts_with("https://")
        {
            return false;
        }
        expected["artwork"] = art.clone();
        true
    }
}

impl App {
    pub(super) fn artwork_action(&mut self, action: &str) {
        let w = &mut self.accounts.wizard;
        if !w.supports_art() {
            return;
        }
        match (w.step, action) {
            (Step::Review, "a:wizard-art-pick") if w.artwork_limit() > 0 => {
                let Some(id) = s(w.selected(), "id").parse::<uuid::Uuid>().ok() else {
                    return;
                };
                let path = format!("/{id}/artwork?base={}", w.data["revision"]);
                // The host streams the user-selected file to this endpoint. The
                // original bytes never enter the model, views or offline drafts.
                let body = json!({"limit":w.artwork_limit()});
                self.wizard_request(action, "PUT", &path, body);
            }
            (Step::Review, "a:wizard-art-remove") if w.attached() => {
                w.art_png.clear();
                w.step = Step::Artwork;
            }
            (Step::Review, "a:wizard-art-preview") if w.attached() => {
                let Some(id) = s(w.selected(), "id").parse::<uuid::Uuid>().ok() else {
                    return;
                };
                let path = format!("/{id}/artwork?base={}", w.data["revision"]);
                self.wizard_request(action, "GET", &path, Value::Null);
            }
            (Step::Artwork, "a:wizard-art-apply") => {
                if !w.attached() {
                    return;
                }
                let body = json!({"base":w.data["revision"],"id":w.selected()["id"],"png":""});
                self.wizard_request(action, "POST", "/artwork", body);
            }
            (Step::Artwork | Step::PreviewArt, "a:wizard-art-cancel") => {
                w.art_png.clear();
                w.step = Step::Review;
            }
            _ => {}
        }
    }

    pub(super) fn preview_art(&mut self, data: Value) {
        if self.accounts.wizard.step == Step::Review
            && let Value::String(png) = data
            && valid_png(&png)
        {
            self.accounts.wizard.art_png = png;
            self.accounts.wizard.step = Step::PreviewArt;
        } else {
            self.notice = "Could not open this image.".into();
        }
    }
}
