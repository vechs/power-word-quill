use super::*;
use quill_design::Glyph;

fn back() -> Node {
    command("Back to library", "a:wizard-back").glyph(Glyph::Back.path())
}
impl App {
    fn wizard_readiness(&self, native: bool) -> Node {
        let wizard = &self.accounts.wizard;
        let review = quill_design::navigation::WizardReview {
            pf2e: wizard.data["system"] == "pf2e",
            exportable: wizard.can_export(),
            provider: wizard.can_publish(),
            reviewed: wizard.sources_reviewed(),
            artwork: wizard.attached(),
            paired: wizard.paired_target().is_some(),
        };
        let status = if native && wizard.step == Step::List && review.pf2e {
            "Save your creations here. Use Campaign wizard in the browser for MCP access, source review and Foundry submission."
        } else {
            review.guidance((!native).then_some(self.accounts.secure))
        };
        caption("small", status).class("wizard-destination")
    }

    /// Each renderer puts this badge in its persistent campaign header.
    pub(crate) fn wizard_system_badge(&self) -> Option<Node> {
        if !self.wizard_active() {
            return None;
        }
        let system = match s(&self.accounts.wizard.data, "system") {
            "" => return None,
            "pf2e" => "PF2e",
            "dnd5e" => "D&D 5e",
            other => other,
        };
        Some(text("strong", system).class("wizard-system"))
    }

    pub(crate) fn wizard_workspace(&self) -> Node {
        use quill_design::navigation::Page;
        let wizard = &self.accounts.wizard;
        let mut header = vec![
            caption(
                "h2",
                if wizard.library_only {
                    "Campaign Library"
                } else {
                    Page::Wizard.title()
                },
            ),
            text("small", s(&self.selected, "campaign")).class("wizard-context"),
        ];
        header.extend(self.wizard_system_badge());
        let mut panel = self.wizard_panel();
        if panel
            .children
            .first()
            .is_some_and(|n| matches!(n.action.as_str(), "a:wizard-back" | "a:wizard-results"))
        {
            header.push(panel.children.remove(0));
        }
        if !self.wizard_guard() && wizard.step == Step::List && wizard.folder.is_empty() {
            let back = self.message("Back");
            let label = Page::from_token(wizard.previous).map_or_else(
                || back.to_owned(),
                |page| format!("{back} · {}", self.message(page.title())),
            );
            header.push(
                button(&label, "a:wizard-exit")
                    .hint(label)
                    .glyph(Glyph::Back.path()),
            );
        }
        group(
            "wizard-workspace",
            vec![group("row wizard-header", header), panel],
        )
    }

    pub(crate) fn wizard_panel(&self) -> Node {
        self.wizard_panel_for(false)
    }

    pub(crate) fn wizard_panel_for(&self, native: bool) -> Node {
        let w = &self.accounts.wizard;
        let mut rows = vec![];
        let pf = w.data["system"] == "pf2e";
        if !self.wizard_active() {
            return group(
                "wizard-panel",
                vec![caption("p", self.wizard_access().guidance())],
            );
        }
        if !w.pending.is_empty()
            && !(w.pending == "a:wizard-rules-check" && self.waiting_for_rules())
        {
            if w.pending == "a:wizard-catalogue" && !w.connected() {
                return group(
                    "wizard-panel",
                    vec![caption("p", "Connecting to the Foundry catalogue…")],
                );
            }
            return group("wizard-panel", vec![caption("p", "Checking campaign…")]);
        }
        if let Some(lookup) = &w.world {
            return self.world_panel(lookup);
        }
        if w.library_only && w.step == Step::List {
            rows.push(row(vec![refresh_button("Refresh", "a:wizard-refresh")]));
            w.library_rows(&mut rows);
            return group("wizard-panel wizard-list", rows);
        }
        if matches!(
            w.step,
            Step::List | Step::Templates | Step::Monsters | Step::Edit
        ) && w.pack.selected.is_none()
        {
            w.source_controls(&mut rows);
        }
        match w.step {
            Step::List => {
                let system = s(&w.data, "system");
                let choices = arr(&w.data, "systems")
                    .iter()
                    .map(|v| (s(v, "id").into(), s(v, "name").into()))
                    .collect();
                if w.drafts().is_empty() {
                    rows.push(labelled(
                        "Game system",
                        select("wizard-system", self.get("wizard-system"), choices),
                    ));
                    rows.push(
                        command("Set game system", "a:wizard-system")
                            .disabled(self.get("wizard-system") == system),
                    );
                }
                if system.is_empty() {
                    rows.push(caption(
                        "p",
                        "Choose the game system before creating library entries.",
                    ));
                } else {
                    rows.push(group(
                        "wizard-creation",
                        vec![
                            caption("h3", "Create"),
                            group(
                                "row wizard-create",
                                vec![
                                    command("Item", "a:wizard-new:item").glyph(Glyph::Sword.path()),
                                    command("Monster", "a:wizard-new:monster")
                                        .glyph(Glyph::GroupAdd.path()),
                                    command("Encounter", "a:wizard-new:encounter")
                                        .glyph(Glyph::Pin.path()),
                                    command("Browse templates", "a:wizard-templates")
                                        .glyph(Glyph::Book.path())
                                        .disabled(!pf),
                                ],
                            ),
                        ],
                    ));
                    let library = vec![
                        caption("h3", "Campaign Library"),
                        refresh_button("Refresh", "a:wizard-refresh"),
                        command("MCP access", "a:wizard-mcp").disabled(!pf),
                    ];
                    rows.push(group("row wizard-library-head", library));
                    rows.push(self.wizard_readiness(native));
                    w.library_rows(&mut rows);
                }
            }
            Step::Monsters | Step::CollectionMonster | Step::DeleteMonster => {
                self.monster_panel(&mut rows)
            }
            Step::Templates => self.template_panel(&mut rows),
            Step::Edit => {
                if w.uses_foundry() {
                    rows.push(caption(
                        "small",
                        "Foundry content · Campaign only · AI and transfer disabled",
                    ));
                }
                rows.push(text(
                    "strong",
                    format!("{} · {}", s(&w.data, "system"), w.kind),
                ));
                rows.push(labelled(
                    "Name",
                    field("textinput", "wizard-name", self.get("wizard-name")),
                ));
                if pf && w.kind == "monster" {
                    if let Some(name) = w.template_origin["name"].as_str() {
                        rows.push(text("small",format!("Foundry template · {name} · Original public notes can be restored. Edited descriptions stay in GM notes.")));
                    }
                    self.monster_destination(&mut rows);
                }
                rows.push(labelled(
                    "Collection",
                    field(
                        "textinput",
                        "wizard-collection",
                        self.get("wizard-collection"),
                    )
                    .hint("Coast/Beacon Hill"),
                ));
                rows.push(caption(
                    "small",
                    "Use / for nested collections. Leave blank for the library root.",
                ));
                if pf
                    && w.kind == "encounter"
                    && let Some((level, count, mixed)) = self.party_estimate()
                {
                    rows.push(
                        button(
                            format!("Use party · {count} characters · level {level}"),
                            "a:wizard-party",
                        )
                        .glyph(Glyph::Group.path()),
                    );
                    if mixed {
                        rows.push(caption("small","Mixed levels. The median rounds up. Adjust the estimate for your group."));
                    }
                }
                rows.push(self.wizard_grid(&w.kind, ""));
                if pf && matches!(w.kind.as_str(), "monster" | "item") {
                    self.pf_editor(&mut rows);
                }
                if w.kind == "encounter" {
                    rows.push(caption("h3", "Creatures"));
                    if pf {
                        rows.push(
                            command("Browse monsters", "a:wizard-monster:browse")
                                .glyph(Glyph::Search.path())
                                .disabled(self.available_group().is_none()),
                        );
                        rows.push(caption("small","Use creatures within four levels of the party. Check XP before saving."));
                    }
                    for i in 0..w.creatures {
                        rows.push(self.wizard_grid("creature", &i.to_string()));
                    }
                    rows.push(row(vec![
                        command("Add creature", "a:wizard-add").disabled(w.creatures == 12),
                        command("Remove last", "a:wizard-remove").disabled(w.creatures == 1),
                    ]));
                    if pf {
                        rows.push(command("Check balance", "a:wizard-balance"));
                    }
                }
                rows.push(labelled(
                    "Description",
                    field(
                        "textarea",
                        "wizard-description",
                        self.get("wizard-description"),
                    ),
                ));
                if pf {
                    rows.push(caption(
                        "small",
                        "Link a Foundry item in a description with [[Fireball]] or specify its type with [[Fireball|Spell]]. Links resolve when you export.",
                    ));
                }
                rows.push(row(vec![
                    command("Discard edits", "a:wizard-back"),
                    command(
                        if w.selected()["status"] == "saved" {
                            "Return to draft"
                        } else {
                            "Save draft"
                        },
                        "a:wizard-draft",
                    )
                    .disabled(pf && w.kind == "monster" && self.monster_scope() != "campaign"),
                    primary(
                        if pf && w.kind == "encounter" {
                            "Save and evaluate"
                        } else {
                            "Save to library"
                        },
                        "a:wizard-save",
                    ),
                ]));
            }
            Step::Balance => {
                rows.push(command("Return to draft", "a:wizard-resume"));
                if let Some(report) = self.wizard_estimate() {
                    rows.push(text(
                        "h3",
                        format!("{} XP · {}", report.xp, report.difficulty),
                    ));
                    rows.push(caption(
                        "small",
                        "Encounter budget only. Terrain and tactics can change the threat.",
                    ));
                    for (i, xp) in report.per_creature.iter().enumerate() {
                        rows.push(text(
                            "p",
                            format!(
                                "Group {} · {} · {} × {} XP",
                                i + 1,
                                self.get(&format!("wizard-{i}-name")),
                                self.get(&format!("wizard-{i}-count")),
                                xp
                            ),
                        ));
                    }
                    rows.push(text(
                        "small",
                        report
                            .budgets
                            .iter()
                            .map(|(name, xp)| format!("{name} {xp}"))
                            .collect::<Vec<_>>()
                            .join(" · "),
                    ));
                    if let Some(suggestion) = self.wizard_loot(report.xp) {
                        rows.push(caption("h3", "Suggested treasure"));
                        rows.push(text(
                            "p",
                            suggestion.replace("[[", "").replace("|Consumable]]", ""),
                        ));
                        rows.push(caption("small","Estimated share of treasure for this level. Adjust for earlier rewards."));
                        rows.push(
                            command("Add to description", "a:wizard-loot")
                                .glyph(Glyph::Add.path())
                                .disabled(self.get("wizard-description").contains(&suggestion)),
                        );
                    }
                    if report.alternatives.is_empty() {
                        rows.push(caption("p","No other threat tier fits a single count change. Try a different level or group."));
                    } else {
                        rows.push(caption("h3", "Try a different threat"));
                        rows.push(caption("small","Change one count in this unsaved draft. Creature levels stay the same."));
                        for change in report.alternatives {
                            rows.push(button(
                                format!(
                                    "{} · {} XP · Group {} × {}",
                                    change.difficulty,
                                    change.xp,
                                    change.group + 1,
                                    change.count
                                ),
                                format!("a:wizard-adjust:{}", change.difficulty),
                            ));
                        }
                    }
                }
            }
            Step::RuleReview => self.rule_panel(&mut rows),
            Step::Review => {
                rows.push(back());
                rows.push(placement(w.selected()));
                w.notice_controls(&mut rows);
                if w.selected()["origin"] == "mcp" {
                    rows.push(caption(
                        "strong",
                        "MCP suggestion · check every field before approving.",
                    ));
                }
                if w.selected()["detached_copy"] == true {
                    rows.push(caption(
                        "small",
                        "Independent copy · source links remain in the original campaign.",
                    ));
                }
                if w.supports_art() {
                    let attached = w.attached();
                    let pick = if attached {
                        "Replace artwork"
                    } else {
                        "Upload artwork"
                    };
                    let mut tools = vec![
                        command(pick, "a:wizard-art-pick")
                            .glyph(Glyph::Palette.path())
                            .disabled(w.artwork_limit() == 0),
                    ];
                    if attached {
                        tools.push(
                            command("View image", "a:wizard-art-preview").glyph(Glyph::Eye.path()),
                        );
                        tools.push(
                            command("Remove image", "a:wizard-art-remove")
                                .glyph(Glyph::Remove.path()),
                        );
                    }
                    rows.push(group("wizard-artwork", vec![
                        text("small",format!("PNG · up to 4096 × 4096 and {} MiB · choosing a file uploads it to this entry",w.artwork_limit() / (1<<20))),
                        row(tools)
                    ]));
                }
                fields::details(&mut rows, w.selected());
                w.rule_buttons(&mut rows);
                if !w.sources_reviewed() {
                    rows.push(
                        command("Review cited sources", "a:wizard-sources")
                            .glyph(quill_design::Glyph::Book.path()),
                    );
                }
                for source in &w.sources {
                    rows.push(group(
                        "card",
                        vec![
                            text("strong", s(source, "title")),
                            text(
                                "small",
                                format!(
                                    "Revision {} · {} {}",
                                    source["version"],
                                    s(source, "speaker"),
                                    s(source, "time")
                                ),
                            ),
                            text("p", s(source, "excerpt")),
                        ],
                    ));
                }
                let mut controls = vec![
                    command("Edit", "a:wizard-edit"),
                    command("Copy via Transfer", "a:wizard-destinations")
                        .disabled(!w.sources_reviewed() || !w.can_export() || w.restricted()),
                    command("Delete", "a:wizard-delete").class("danger"),
                ];
                rows.push(self.wizard_readiness(native));
                if let Some(destination) = w.publication_destination() {
                    rows.push(caption("small", destination));
                    let label = if let Some(target) = w.paired_target() {
                        rows.push(text(
                            "strong",
                            format!("{} · {}", s(target, "relay_url"), s(target, "world")),
                        ));
                        if !arr(&w.selected()["draft"], "preserved").is_empty() {
                            rows.push(caption("small","Preserved records stay in PWQ. Check the proposed mechanics in Foundry."));
                        }
                        "Send for GM approval"
                    } else {
                        "Review for Foundry"
                    };
                    controls.push(
                        command(label, "a:wizard-review")
                            .disabled(!w.ready_to_publish(self.accounts.secure)),
                    );
                }
                rows.push(row(controls));
            }
            Step::PreviewArt => {
                rows.push(text("h3", s(&w.selected()["draft"], "name")));
                rows.push(
                    text("img", "Campaign artwork")
                        .value(format!("data:image/png;base64,{}", w.art_png))
                        .class("wizard-art-preview"),
                );
                rows.push(command("Back", "a:wizard-art-cancel"));
            }
            Step::Artwork => {
                rows.push(text("h3", s(&w.selected()["draft"], "name")));
                rows.push(caption("p", "Remove this artwork from the campaign entry?"));
                rows.push(row(vec![
                    command("Cancel", "a:wizard-art-cancel"),
                    command("Remove image", "a:wizard-art-apply").class("danger"),
                ]));
            }
            Step::Destinations => {
                rows.push(back());
                rows.push(caption("h3", "Choose a destination"));
                rows.push(text("strong", s(&w.selected()["draft"], "name")));
                if w.destinations.is_empty() {
                    rows.push(caption("p","No other eligible campaigns. Choose the same game system in another campaign where you are GM."));
                }
                for (i, dest) in w.destinations.iter().enumerate() {
                    rows.push(
                        button(
                            format!("{} · {}", s(dest, "workspace"), s(dest, "campaign")),
                            format!("a:wizard-target:{i}"),
                        )
                        .class("foundry-entry"),
                    );
                }
            }
            Step::ConfirmCopy => {
                rows.push(back());
                if let Some(dest) = w.destination() {
                    rows.push(caption("h3", "Copy this library entry?"));
                    rows.push(text("strong", s(&w.selected()["draft"], "name")));
                    rows.push(placement(w.selected()));
                    w.notice_controls(&mut rows);
                    rows.push(text(
                        "p",
                        format!("To {} · {}", s(dest, "workspace"), s(dest, "campaign")),
                    ));
                    rows.push(caption("p", "The destination GMs can read and edit the new copy. The original stays here and nothing is sent to Foundry."));
                    rows.push(primary("Confirm copy", "a:wizard-transfer"));
                }
            }
            Step::Delete => {
                rows.push(text("strong", s(&w.selected()["draft"], "name")));
                rows.push(caption(
                    "p",
                    "Delete this campaign library entry? This does not remove anything in Foundry.",
                ));
                rows.push(row(vec![
                    back(),
                    command("Delete entry", "a:wizard-confirm").class("danger"),
                ]));
            }
            Step::Authorise => {
                rows.push(back());
                if let Some(count) = w.approved["preserved_count"].as_u64() {
                    rows.push(text(
                        "strong",
                        format!("{count} preserved records will stay in PWQ."),
                    ));
                }
                fields::details(&mut rows, &w.approved);
                rows.push(caption("h3", "Foundry destination"));
                rows.push(text(
                    "strong",
                    format!(
                        "{} · {}",
                        s(&w.approved, "relay_url"),
                        s(&w.approved, "world")
                    ),
                ));
                if let Some(destination) = w.publication_destination() {
                    rows.push(caption("strong", destination));
                }
                if w.approved["draft"]["kind"] == "encounter" {
                    rows.push(caption("small", "The GM can match existing NPCs in Foundry. Placing hidden tokens and hidden combatants without initiative requires separate approval."));
                }
                rows.push(caption("small","Enter your separate GM library token, never the relay’s GM registration key. The active GM must approve creation in Foundry."));
                rows.push(secret("GM library token", "wizard-token"));
                rows.push(
                    command("Send for GM approval", "a:wizard-send")
                        .disabled(!w.ready_to_publish(self.accounts.secure)),
                );
            }
            Step::Sending => {
                rows.push(caption("p","Waiting for the active GM to confirm in Foundry. Closing this panel cannot undo an approved creation."));
            }
            Step::Result => {
                rows.push(caption("strong",match w.outcome.as_str(){
                    "created"=>"Created in Foundry. Your campaign library entry is unchanged.",
                    "reused" if w.approved["draft"]["kind"] == "item"=>"The GM chose an existing Foundry item. No copy was created and no edits were applied.",
                    "rejected"=>"The GM declined the request.",
                    "conflict"=>"Check for duplicate names or a changed destination in Foundry before sending again.",
                    "partial" if w.approved["draft"]["kind"] != "encounter"=>"Export incomplete. Check PWQ Exports and the pwq-artwork folder in Foundry before sending again.",
                    "partial"=>"Some documents may already exist. Check Scenes, Journals and the combat tracker in Foundry before sending again.",
                    "created_legacy"=>"Foundry confirmed creation. This connection did not report full encounter support. Check Scenes, Journals and the combat tracker before taking further action.",
                    "unsupported_notices"=>"Nothing sent. Update the relay and Foundry connector to preserve game notices, then reconnect the GM.",
                    "unsupported_artwork"=>"Nothing sent. Update the relay and Foundry connector to support artwork, then reconnect the GM.",
                    "unsupported_template"=>"Nothing sent. Update the relay and Foundry connector to support native creature templates, then reconnect the GM.",
                    "unsupported_profiles"=>"Nothing sent. Update the relay and Foundry connector to preserve these Rule Elements, then reconnect the GM.",
                    "unsupported_range"=>"Nothing sent. The relay and connector must both support ranged strikes. Update them and reconnect the GM.",
                    "unsupported_encounter"=>"Nothing sent. The connected module does not advertise linked encounters. Update the connector and reconnect the GM.",
                    "unavailable" if w.paired_target().is_some()=>"Could not open GM review. Check the paired relay and active GM connection. Verify the destination in Foundry before resending.",
                    "unavailable"=>"Could not connect. Check the relay and GM library token.",
                    _=>"Creation was not confirmed. Check Foundry before sending another request.",
                }));
                if w.outcome == "created" && w.approved["draft"]["kind"] == "encounter" {
                    rows.push(caption(
                        "small",
                        "Check PWQ Exports in Scenes and Journals, then check the combat tracker.",
                    ));
                }
                rows.push(back());
            }
            Step::Mcp => self.mcp_panel(&mut rows),
        }
        group(
            match w.step {
                Step::List => "wizard-panel wizard-list",
                Step::Edit => "wizard-panel wizard-edit",
                Step::Review | Step::Artwork | Step::PreviewArt => "wizard-panel wizard-review",
                Step::Monsters
                | Step::CollectionMonster
                | Step::DeleteMonster
                | Step::Templates => "wizard-panel wizard-templates",
                Step::Balance => "wizard-panel wizard-balance",
                Step::RuleReview => "wizard-panel wizard-rules",
                Step::Mcp => "wizard-panel wizard-mcp",
                Step::Destinations | Step::ConfirmCopy => "wizard-panel wizard-copy",
                Step::Delete => "wizard-panel wizard-delete",
                Step::Sending | Step::Result | Step::Authorise => "wizard-panel wizard-submit",
            },
            rows,
        )
    }
}

impl App {
    fn mcp_panel(&self, rows: &mut Vec<Node>) {
        rows.push(back());
        rows.push(caption("h3", "MCP access"));
        rows.push(text(
            "p",
            format!("{}/api/v1/wizard/mcp", self.accounts.base),
        ));
        rows.push(caption("small","Give this key only to a trusted MCP client. It can propose drafts for this campaign. Issuing a key replaces the previous key and expires after 24 hours."));
        if self.accounts.wizard.mcp.is_empty() {
            rows.push(labelled(
                "Allow the model to read permitted session dialogue and cloneable documents",
                field("checkbox", "wizard-context", "")
                    .checked(self.get("wizard-context") == "true"),
            ));
            rows.push(command("Issue 24-hour key", "a:wizard-issue"));
        } else {
            rows.push(caption(
                "small",
                "Key issued. Copy once before closing. Clear your clipboard after use.",
            ));
            rows.push(Node {
                readonly: true,
                ..field("password", "wizard-issued", "").hint("••••••••••••••••")
            });
            rows.push(command("Copy new key", "a:wizard-copy"));
        }
        rows.push(command("Revoke key", "a:wizard-revoke").class("danger"));
    }
}

fn status(entry: &Value) -> &'static str {
    if entry["status"] == "saved" {
        "Saved"
    } else {
        "Draft"
    }
}
fn placement(entry: &Value) -> Node {
    let path = s(entry, "collection");
    let (category, _) = quill_design::vtt::creation_category(s(&entry["draft"], "kind"));
    let mut labels = vec![status(entry), "Campaign Library"];
    if !path.is_empty() {
        labels.push(path);
    }
    labels.push(category);
    text("small", labels.join(" · "))
}

impl Wizard {
    fn library_rows(&self, rows: &mut Vec<Node>) {
        if self.data["system"] == "pf2e" {
            rows.push(
                command("Monster collections", "a:wizard-monster:manage").glyph(Glyph::Book.path()),
            );
        }
        if self.drafts().is_empty() {
            rows.push(caption("small", "No creations yet."));
            return;
        }
        rows.push(group(
            "row wizard-filter",
            [("", "All"), ("saved", "Saved"), ("draft", "Drafts")]
                .into_iter()
                .map(|(filter, label)| {
                    command(label, format!("a:wizard-filter:{filter}"))
                        .disabled(filter == self.filter)
                })
                .collect(),
        ));
        if !self.folder.is_empty() {
            rows.push(row(vec![
                command("Up one level", "a:wizard-up").glyph(Glyph::Back.path()),
                text("strong", &self.folder),
            ]));
        }
        let library = self.library();
        if library.categories.is_empty() && library.folders.is_empty() {
            rows.push(caption("small", "No matching entries in this collection."));
        }
        for (i, (label, count)) in library.folders.into_iter().enumerate() {
            rows.push(
                button(format!("{label} · {count}"), format!("a:wizard-folder:{i}"))
                    .class("foundry-entry")
                    .glyph(Glyph::Folder.path()),
            );
        }
        for (kind, entries) in library.categories {
            let (label, glyph) = quill_design::vtt::creation_category(kind);
            rows.push(caption("strong", label));
            for i in entries {
                let entry = &self.drafts()[i];
                let origin = if entry["origin"] == "mcp" {
                    " · MCP suggestion"
                } else {
                    ""
                };
                rows.push(
                    button(
                        format!("{} · {}{origin}", s(&entry["draft"], "name"), status(entry)),
                        format!("a:wizard-view:{i}"),
                    )
                    .class("foundry-entry")
                    .glyph(glyph.path()),
                );
            }
        }
    }
}

impl Wizard {
    fn notice_controls(&self, rows: &mut Vec<Node>) {
        let sources = arr(self.selected(), "game_sources");
        if sources.is_empty() {
            return;
        }
        rows.push(command("Licenses", "a:wizard-notices").glyph(Glyph::Book.path()));
        let mut seen = std::collections::HashSet::new();
        for source in sources {
            rows.push(text(
                "strong",
                format!("{} · {}", s(source, "publication"), s(source, "license")),
            ));
            if self.show_notices {
                let body = if let Some(key) = source["notice_id"].as_str() {
                    if !seen.insert(key) {
                        continue;
                    }
                    s(&self.data["game_notices"], key)
                } else {
                    s(source, "notice")
                };
                rows.push(text("small", body));
            }
        }
    }
}
