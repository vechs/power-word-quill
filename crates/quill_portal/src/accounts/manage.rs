//! Account security and device administration.
use super::*;

fn device_title(d: &Value) -> &str {
    if d["current"] == true {
        return "This browser";
    }
    match s(d, "label") {
        "" | "Browser" => match s(d, "kind") {
            "browser" => "Browser session",
            "qr" => "QR login",
            _ => "Application token",
        },
        label => label,
    }
}

fn device_history(device: &Value, devices: &Value) -> Node {
    let mut rows = vec![text(
        "small",
        format!("Device reference · #{}", short(s(device, "id"))),
    )];
    if let Some(parent) = list(devices)
        .iter()
        .find(|v| v["id"] == device["approved_by"])
    {
        rows.push(text(
            "small",
            format!("Approved by {}", device_title(parent)),
        ));
    }
    for (key, label) in [("created", "Connected"), ("expires", "Expires")] {
        if let Some(time) = device[key].as_str() {
            rows.push(row(vec![caption("small", label), local_time(time)]));
        }
    }
    group("", rows)
}

fn connected(device: &Value, now: &str) -> Node {
    let date = s(device, "created");
    let (Ok(start), Ok(end)) = (
        date.parse::<jiff::Timestamp>(),
        now.parse::<jiff::Timestamp>(),
    ) else {
        return local_time(date);
    };
    let seconds = end.as_second().saturating_sub(start.as_second());
    let (amount, unit) = match seconds {
        ..60 => return caption("small", "Connected just now"),
        60..3600 => (seconds / 60, "minute"),
        3600..86400 => (seconds / 3600, "hour"),
        _ => (seconds / 86400, "day"),
    };
    text(
        "small",
        format!(
            "Connected {amount} {unit}{} ago",
            if amount == 1 { "" } else { "s" }
        ),
    )
}

fn affected(devices: &Value, except: &str, only_children: bool) -> Node {
    let affected = list(devices).iter().filter(|d| {
        if only_children {
            d["approved_by"] == except
        } else {
            s(d, "id") != except
        }
    });
    let mut rows = vec![];
    for device in affected {
        rows.push(row(vec![
            text("strong", device_title(device)),
            local_time(s(device, "created")),
        ]));
    }
    group(if rows.is_empty() { "" } else { "card" }, rows)
}

impl App {
    pub(super) fn settings_view(&self) -> Node {
        let a = &self.accounts;
        let mut view = vec![row(vec![
            caption("h1", "Security"),
            command("Refresh", "a:settings-refresh").glyph("refresh"),
        ])];
        if a.qr {
            view.push(caption(
                "p",
                "Sign in with a password or linked provider to manage account security.",
            ));
            return group("", view);
        }
        view.extend([
            caption("h3", "Sign-in details"),
            row(vec![
                command("Contact email", "a:email"),
                command("Change password", "a:password"),
                command("Authenticator", "a:factor"),
                command("My characters", "a:players:"),
                command("Account activity", "a:activity"),
            ]),
            caption("h3", "Devices"),
            row(vec![
                command("New device token", "a:new-device"),
                command("Sign out other devices", "a:others"),
            ]),
            field("search", "device-search", self.get("device-search"))
                .hint("Find a device by name or #reference"),
        ]);
        for device in list(&a.devices)
            .iter()
            .filter(|d| device_matches(d, self.get("device-search")))
        {
            let mut card = vec![
                text("strong", device_title(device)),
                connected(device, &self.now),
                command("Details", format!("a:device-details:{}", s(device, "id"))),
            ];
            if device["current"] != true {
                card.push(command("Revoke", format!("a:device:{}", s(device, "id"))));
            }
            view.push(group("row card", card));
        }
        let mut ids = std::collections::BTreeSet::new();
        for key in arr(&a.links, "enabled")
            .iter()
            .chain(arr(&a.links, "linked"))
            .filter_map(Value::as_str)
        {
            if let Some(name) = provider(key)
                && ids.insert(key)
            {
                let linked = arr(&a.links, "linked").iter().any(|k| k == key);
                view.push(row(vec![
                    text("strong", name),
                    button(
                        if linked { "Unlink" } else { "Link" },
                        format!("a:link:{key}"),
                    ),
                ]));
            }
        }
        group("admin-page", view)
    }
    pub(super) fn manage_modal(&self) -> Node {
        let d = &self.accounts.detail;
        let current = || secret("Current password", "current");
        match self.modal.as_str() {
            "a:password" => sheet(
                "Change password",
                vec![
                    current(),
                    secret("New password (12 to 512 bytes)", "next"),
                    secret("Repeat new password", "again"),
                    caption(
                        "p",
                        "All browser sessions and device tokens will be revoked. Linked sign-in providers stay connected.",
                    ),
                    affected(&self.accounts.devices, "", false),
                    primary("Change password and sign out", "a:change-password"),
                ],
            ),
            "a:email" => {
                let mut rows = vec![
                    labelled("Contact email", field("email", "email", self.get("email"))),
                    caption(
                        "small",
                        "Saving an address clears verification. Verify the saved address to use password recovery.",
                    ),
                    current(),
                    primary("Save", "a:save-email"),
                ];
                if d["recovery"] == true && d["saved"] == true {
                    if d["verified"] == true {
                        rows.push(caption("p", "Saved address verified."));
                    } else {
                        rows.extend([
                            caption("p", "Use your currently saved address."),
                            command("Send verification code", "a:send-verify"),
                            secret("Verification code", "verify-code"),
                            command("Verify email", "a:verify-email"),
                        ]);
                    }
                }
                sheet("Contact email", rows)
            }
            "a:factor" => {
                let mut rows = vec![caption(
                    "p",
                    "Protect password sign-ins with an authenticator. Other sign-in providers use their own security settings.",
                )];
                if d["active"] == true {
                    rows.extend([
                        text("p", format!("{} recovery codes remaining.", d["remaining"])),
                        current(),
                        secret("Authenticator or recovery code", "factor"),
                        command(
                            "Disable authenticator and sign out other devices",
                            "a:disable-factor",
                        ),
                    ]);
                } else if d["available"] == true {
                    rows.extend([caption("p","Download a private setup file with one-time recovery codes. Keep them safe and delete the file after setup."),
                        current(), primary("Download setup file","a:setup-factor")]);
                } else {
                    rows.push(caption(
                        "p",
                        "Your server operator has not enabled authenticators.",
                    ));
                }
                sheet("Authenticator", rows)
            }
            "a:confirm-factor" => sheet(
                "Enable authenticator",
                vec![
                    caption(
                        "p",
                        "Use the setup key from the download in your authenticator app. Save the recovery codes separately and delete the file. Enter the six-digit code within ten minutes.",
                    ),
                    current(),
                    secret("Authenticator code", "factor"),
                    primary("Enable and sign out other devices", "a:enable-factor"),
                ],
            ),
            "a:others" => sheet(
                "Keep only this browser session",
                vec![
                    current(),
                    caption(
                        "p",
                        "Other browsers, app tokens and QR sessions will be signed out. Downloaded copies remain on those devices.",
                    ),
                    affected(
                        &self.accounts.devices,
                        list(&self.accounts.devices)
                            .iter()
                            .find(|d| d["current"] == true)
                            .map_or("", |d| s(d, "id")),
                        false,
                    ),
                    primary("Sign out other devices", "a:logout-others"),
                ],
            ),
            "a:device-details" => dialog(
                device_title(d),
                vec![device_history(d, &self.accounts.devices)],
            ),
            "a:device" => sheet(
                "Revoke this login?",
                vec![
                    text("strong", device_title(d)),
                    device_history(d, &self.accounts.devices),
                    caption("p", "This also ends any QR logins approved by this device."),
                    affected(&self.accounts.devices, s(d, "id"), true),
                    row(vec![
                        command("Cancel", "close"),
                        command("Revoke login", "a:revoke-device").class("danger"),
                    ]),
                ],
            ),
            "a:new-device" => sheet(
                "Connect a device",
                vec![
                    labelled(
                        "Device name",
                        field("textinput", "device", self.get("device")),
                    ),
                    primary("Create token", "a:create-device"),
                ],
            ),
            "a:show-key" => sheet(
                "Single-use key",
                vec![
                    caption("p", "Save this key now. It cannot be displayed again."),
                    text("p", self.get("key")),
                    primary("Copy", "a:copy"),
                ],
            ),
            "a:link" => {
                let key = self.get("provider");
                let linked = arr(&self.accounts.links, "linked").iter().any(|k| k == key);
                dialog(
                    provider(key).unwrap_or("Provider"),
                    vec![
                        text(
                            "p",
                            if linked {
                                "Stop new sign-ins with this identity? Existing devices will remain signed in."
                            } else {
                                "Link an identity you control to this account?"
                            },
                        ),
                        primary(if linked { "Unlink" } else { "Link" }, "a:change-link"),
                    ],
                )
            }
            "a:activity" | "a:audit" => {
                let mut rows = vec![];
                for event in list(d) {
                    let message = ["actor", "action", "subject", "previous", "next"]
                        .into_iter()
                        .map(|key| s(event, key))
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    rows.push(group(
                        "card",
                        vec![local_time(s(event, "at")), text("p", message)],
                    ));
                }
                if rows.is_empty() {
                    rows.push(caption("p", "No activity recorded yet."));
                }
                if self.modal == "a:audit" && rows.len() >= 50 {
                    rows.push(command("Earlier activity", "a:earlier"));
                }
                dialog(
                    if self.modal == "a:audit" {
                        "Workspace activity"
                    } else {
                        "Account activity"
                    },
                    rows,
                )
            }
            _ => self.workspace_modal(),
        }
    }
    pub(super) fn manage_action(&mut self, action: &str, _value: &str) {
        match action {
            "a:settings-refresh" => self.accounts_load(),
            "a:email" => self.request(action, "GET", "/account/email", Value::Null),
            "a:factor" => self.request(action, "GET", "/account/factor", Value::Null),
            "a:send-verify" => {
                self.request("a:verify-sent", "POST", "/account/email/request", json!({}));
                self.fields.remove("current");
            }
            "a:verify-email" => {
                self.request(
                    "a:verified",
                    "POST",
                    "/account/email/verify",
                    json!({"code":self.get("verify-code")}),
                );
                self.fields.clear();
            }
            "a:setup-factor" => {
                self.request(
                    "a:setup-factor",
                    "POST",
                    "/account/factor",
                    json!({"current":self.get("current")}),
                );
                self.fields.clear();
            }
            "a:enable-factor" | "a:disable-factor" => {
                let path = if action == "a:enable-factor" {
                    "/account/factor/confirm"
                } else {
                    "/account/factor/disable"
                };
                self.request(
                    "a:factor-updated",
                    "POST",
                    path,
                    json!({"current":self.get("current"),"factor":self.get("factor")}),
                );
                self.fields.clear();
            }
            "a:activity" => self.request(action, "GET", "/account/activity", Value::Null),
            "a:audit" | "a:earlier" => {
                let mut path = format!("{}/audit", self.root());
                if action == "a:earlier"
                    && let Some(last) = list(&self.accounts.detail).last()
                {
                    path.push_str(&format!(
                        "?before={}",
                        last["id"]
                            .as_str()
                            .map_or_else(|| last["id"].to_string(), str::to_owned)
                    ));
                }
                self.request("a:audit", "GET", &path, Value::Null);
            }
            "a:password" | "a:others" | "a:new-device" => self.open(action),
            "a:change-password" => {
                if self.get("next") != self.get("again") {
                    self.notice = "New passwords must match.".into();
                    return;
                }
                if !(12..=512).contains(&self.get("next").len()) {
                    self.notice = "Use a password of 12 to 512 bytes.".into();
                    return;
                }
                self.request(
                    "a:password-changed",
                    "POST",
                    "/account/password",
                    json!({"current":self.get("current"),"replacement":self.get("next")}),
                );
                self.fields.clear();
            }
            "a:save-email" => {
                self.request(
                    "a:email-updated",
                    "POST",
                    "/account/email",
                    json!({"current":self.get("current"),"email":self.get("email").trim()}),
                );
                self.fields.remove("current");
            }
            "a:logout-others" => {
                self.request(
                    "a:saved",
                    "POST",
                    "/account/logout-others",
                    json!({"current":self.get("current")}),
                );
                self.fields.remove("current");
            }
            "a:create-device" => self.request(
                "a:key",
                "POST",
                "/devices",
                json!({"label":self.get("device").trim()}),
            ),
            "a:copy" => self.effect(json!({"kind":"a:copy","value":self.get("key")})),
            "a:copied" => self.notice = "Copied.".into(),
            "a:revoke-device" => self.request(
                "a:saved",
                "DELETE",
                &format!("/devices/{}", s(&self.accounts.detail, "id")),
                Value::Null,
            ),
            a if a.starts_with("a:device-details:") => {
                if let Some(device) = list(&self.accounts.devices)
                    .iter()
                    .find(|v| v["id"] == a[17..])
                {
                    self.accounts.detail = device.clone();
                    self.open("a:device-details");
                }
            }
            a if a.starts_with("a:device:") => {
                let Some(device) = list(&self.accounts.devices)
                    .iter()
                    .find(|d| d["current"] != true && d["id"] == a[9..])
                else {
                    return;
                };
                self.accounts.detail = device.clone();
                self.open("a:device");
            }
            a if a.starts_with("a:link:") && provider(&a[7..]).is_some() => {
                self.open("a:link");
                self.set("provider", &a[7..]);
            }
            "a:change-link" => {
                let key = self.get("provider");
                if provider(key).is_none() {
                    return;
                }
                let linked = arr(&self.accounts.links, "linked").iter().any(|v| v == key);
                self.request(
                    if linked { "a:saved" } else { "a:redirect" },
                    if linked { "DELETE" } else { "POST" },
                    &format!("/oauth/link/{key}"),
                    Value::Null,
                );
            }
            _ => self.workspace_action(action),
        }
    }
    pub(super) fn manage_reply(&mut self, tag: &str, data: Value) {
        match tag {
            "a:email" => {
                self.open(tag);
                self.set("email", s(&data, "email"));
                self.accounts.detail = json!({
                    "saved": !s(&data, "email").is_empty(),
                    "recovery": data["recovery"],
                    "verified": data["verified"]
                });
            }
            "a:email-updated" | "a:verified" => {
                self.close();
                self.accounts_action("a:email", "");
            }
            "a:verify-sent" => {
                self.notice = "Check your saved email for a verification code.".into()
            }
            "a:factor" => {
                self.open(tag);
                self.accounts.detail = data;
            }
            "a:factor-updated" => {
                self.close();
                self.accounts_load();
                self.notice = "Authenticator settings updated. Other devices signed out.".into();
            }
            "a:setup-factor" => {
                let codes = arr(&data, "recovery")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                let key = s(&data, "setup");
                self.effect(json!({"kind":"download","name":"pwq-private-setup.txt","text":format!("Power Word Quill authenticator setup\nEnter this time-based setup key (SHA1, six digits, 30 seconds) in your authenticator.\n{key}\n\nKeep these single-use recovery codes securely, separate from your password.\n{codes}\n\nDelete this file after setup.\n")}));
                self.open("a:confirm-factor");
            }
            "a:activity" | "a:audit" => {
                self.open(tag);
                self.accounts.detail = data;
            }
            "a:saved" => {
                self.close();
                self.accounts_load();
            }
            "a:password-changed" => {
                self.logout();
                self.notice = "Password changed. Sign in again on each device.".into();
            }
            "a:key" => {
                self.open("a:show-key");
                self.set("key", s(&data, "token"));
                self.accounts_load();
            }
            "a:redirect" => self.effect(json!({"kind":"a:redirect","url":data["url"]})),
            _ => self.workspace_reply(tag, data),
        }
    }
}
