//! Local setup guidance. A copied snapshot never grants access or opens a socket.
use super::*;
use quill_design::Glyph;

const MANIFEST: &str =
    "https://github.com/vechs/power-word-quill-connector/releases/latest/download/module.json";

#[derive(Default)]
pub(super) struct Setup {
    step: Option<Step>,
    request: u32,
    reading: bool,
    result: Vec<Node>,
}

#[derive(PartialEq, Clone, Copy)]
enum Step {
    Install,
    Register,
    Check,
}

impl Setup {
    pub(super) fn active(&self) -> bool {
        self.step.is_some()
    }

    pub(super) fn receive(&mut self, msg: &Value) {
        if self.step != Some(Step::Check) || !self.reading || msg["request"] != self.request {
            return;
        }
        self.reading = false;
        self.result = checks(msg);
    }
}

fn checks(msg: &Value) -> Vec<Node> {
    if msg["valid"] != true {
        return vec![caption(
            "p",
            "Copy a fresh setup check from the connector and allow clipboard access. Never paste a registration key here.",
        )];
    }
    let mut rows = vec![caption("small", "Connector snapshot · local to this tab")];
    let version = s(msg, "version");
    let mut parts = version.split('.');
    let supported = parts.clone().count() == 3
        && parts.all(|part| {
            !part.is_empty() && part.len() <= 5 && part.bytes().all(|c| c.is_ascii_digit())
        });
    if !supported || msg["generation"] != 14 || msg["protocol"] != 1 {
        rows.push(caption(
            "p",
            "Check your version. Use Foundry VTT 14 and update the connector from its manifest.",
        ));
        return rows;
    }
    rows.push(text("strong", format!("✓ Foundry 14 · Connector {version}")).class("setup-pass"));
    for (field, pass, fail) in [
        (
            "origin",
            "✓ Foundry address matches",
            "Check the Foundry HTTPS origin in campaign settings.",
        ),
        (
            "relay",
            "✓ Relay address matches",
            "Use this campaign’s relay URL in Foundry.",
        ),
        (
            "world",
            "✓ World ID matches",
            "Open the configured world or correct its ID in campaign settings.",
        ),
    ] {
        if msg[field] == false {
            rows.push(caption("p", fail));
            return rows;
        }
        if msg[field] == true {
            rows.push(caption("p", pass).class("setup-pass"));
        } else if field != "origin" {
            return rows;
        }
    }
    rows.push(
        caption(
            "p",
            if msg["gm"] == true {
                "✓ Active GM connected"
            } else {
                "✓ Player registration connected"
            },
        )
        .class("setup-pass"),
    );
    rows.push(if msg["library"] == true {
        caption("p","✓ Library enabled in Foundry").class("setup-pass")
    } else {
        caption("p","Library off · optional. Enable Allow desktop library and reconnect to share permitted documents.")
    });
    rows.push(caption("small","This check reflects the connection when copied. Each player must approve their own setup. Open Library to check the documents visible to you."));
    rows
}

impl App {
    pub(super) fn setup_action(&mut self, action: &str) {
        let paired = self.get("relay-stream") == "paired";
        let relay = &mut self.accounts.relay;
        let d = &relay.preset;
        if d["configured"] != true || d["provider"] != "foundry" {
            return;
        }
        let setup = &mut relay.setup;
        match action {
            "a:relay-guide" => {
                setup.step = Some(if d["editable"] == true {
                    Step::Install
                } else {
                    Step::Register
                })
            }
            "a:relay-guide-register" if setup.active() => setup.step = Some(Step::Register),
            "a:relay-guide-check" if setup.active() || paired => setup.step = Some(Step::Check),
            "a:relay-guide-done" => setup.step = None,
            "a:relay-guide-manifest" if setup.step == Some(Step::Install) => {
                self.effect(json!({"kind":"a:copy","value":MANIFEST}));
                return;
            }
            "a:relay-guide-url" if setup.step == Some(Step::Register) => {
                let effect = json!({"kind":"a:copy","value":d["relay_url"]});
                self.effect(effect);
                return;
            }
            "a:relay-guide-read" if setup.step == Some(Step::Check) && !setup.reading => {
                setup.reading = true;
                setup.request = setup.request.wrapping_add(1);
                setup.result.clear();
                let effect = json!({"kind":"a:relay-check","epoch":self.form_epoch,"request":setup.request,
                    "relay":d["relay_url"],"world":d["world"],"origin":d["foundry_origin"]});
                self.effect(effect);
                return;
            }
            _ => return,
        }
        setup.result.clear();
        setup.reading = false;
        self.notice.clear();
    }

    pub(super) fn setup_view(&self, mut rows: Vec<Node>) -> Node {
        let relay = &self.accounts.relay;
        let setup = &relay.setup;
        let d = &relay.preset;
        let paired = self.get("relay-stream") == "paired";
        let owner = d["editable"] == true && !paired;
        let copy = |label, action| command(label, action).glyph(Glyph::Copy.path());
        match setup.step {
            Some(Step::Install) => {
                rows.push(caption("h3", "1 of 3 · Install the connector"));
                rows.push(caption("p","In Foundry VTT 14, open Add-on Modules → Install Module. Paste the manifest URL and install PW: Quill (Connector)."));
                rows.push(copy("Copy manifest URL", "a:relay-guide-manifest"));
                rows.push(caption("p","Launch the world as GM. Enable the connector under Manage Modules and save changes."));
                rows.push(primary("Register world", "a:relay-guide-register"));
            }
            Some(Step::Register) => {
                rows.push(caption(
                    "h3",
                    if owner {
                        "2 of 3 · Register world"
                    } else {
                        "1 of 2 · Register player"
                    },
                ));
                rows.push(text("strong", s(d, "world")));
                rows.push(text("p", s(d, "relay_url")));
                if owner {
                    rows.push(copy("Copy relay URL", "a:relay-guide-url"));
                    rows.push(caption("p","As active GM, open Configure Settings → PW: Quill (Connector) → Configure relay. Check the world ID and paste the relay URL."));
                    if !relay.gm_key.is_empty() {
                        rows.push(copy("Copy GM registration key", "a:relay-key"));
                        rows.push(caption("small","Paste this private key into GM relay key before closing this panel. Use a separate GM desktop key for library access."));
                    } else if d["managed"] == true {
                        rows.push(caption("small","Keep a saved key by leaving it blank. To retrieve the key again, edit and save the managed settings as owner."));
                    } else {
                        rows.push(caption("small","Use the GM key supplied by your relay operator. Leave a saved key blank to keep it."));
                    }
                    rows.push(caption("p","Choose Save and connect. Keep the active GM online while players register."));
                } else {
                    rows.push(caption("p","Paste your setup in Configure relay as your own player, approve the replacement and choose Save and connect. This replaces your previous token. The active GM must be online."));
                    rows.push(caption("small","Enable Allow desktop library for document access. Return here after connecting to check the registration."));
                }
                if !owner && !paired && d["browser"] == true && self.accounts.secure {
                    rows.push(
                        primary("Copy player setup", "a:relay-copy").glyph(Glyph::Copy.path()),
                    );
                }
                let mut buttons = vec![];
                if owner {
                    buttons.push(command("Back", "a:relay-guide"));
                }
                buttons.push(primary("Verify connection", "a:relay-guide-check"));
                rows.push(row(buttons));
            }
            Some(Step::Check) => {
                rows.push(caption(
                    "h3",
                    if owner {
                        "3 of 3 · Verify connection"
                    } else {
                        "2 of 2 · Verify connection"
                    },
                ));
                rows.push(caption("p","Reopen the connector in Foundry. Under Verify setup in PWQ, choose Copy setup check. If missing, update the module."));
                rows.push(caption("small","Check clipboard reads a five-minute snapshot on this device. Nothing is uploaded."));
                rows.push(
                    primary("Check clipboard", "a:relay-guide-read")
                        .glyph(Glyph::Checklist.path())
                        .disabled(setup.reading),
                );
                rows.extend(setup.result.iter().cloned());
                if !paired {
                    rows.push(command("Back", "a:relay-guide-register"));
                }
            }
            None => {}
        }
        rows.push(command("Return to relay", "a:relay-guide-done"));
        sheet("Connect Foundry", vec![group("relay-setup", rows)])
    }
}
