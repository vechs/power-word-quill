//! Account screens and workspace state. No DOM or credential storage dependency.
use super::*;
mod billing;
mod dashboards;
mod bridge;
mod grants;
mod handoffs;
mod library;
mod licenses;
mod manage;
mod plugins;
mod surfaces;
mod policy;
pub(crate) mod preferences;
mod relay;
mod router;
mod wizard;
mod workspace;
use policy::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PreferencesFocus {
    Title,
    Offers,
}

#[derive(Default)]
pub(crate) struct State {
    billing: billing::Billing,
    admin_section: Option<(u64, workspace::Section)>,
    licenses: Option<Vec<licenses::License>>,
    bridge: bridge::Bridge,
    relay: relay::Relay,
    wizard: wizard::Wizard,
    refresh: u64,
    return_to: String,
    pub(super) focus_preferences: Option<PreferencesFocus>,
    pub(super) saving: Option<(quill_design::preferences::Preferences, String)>,
    mic: Option<(String, String)>,
    origin: String,
    base: String,
    invite: String,
    secure: bool,
    qr: bool,
    pub(super) menu: bool,
    pub(super) focus_login: bool,
    settings: bool,
    return_to_workspace: bool,
    providers: Value,
    optional: bool,
    registering: bool,
    recovery: bool,
    factor: bool,
    forgotten: bool,
    resetting: bool,
    invalid_username: bool,
    invalid_password: bool,
    proof: String,
    provider: String,
    attempt: u64,
    qr_id: String,
    qr_image: String,
    spaces: Vec<Value>,
    preferred: String,
    preferred_session: String,
    last_sessions: std::collections::HashMap<String, String>,
    new_campaign: String,
    limit: usize,
    filter: String,
    expanded_campaign: String,
    review: Value,
    devices: Value,
    handoffs: Value,
    incoming: usize,
    usage: Value,
    members: Value,
    workers: Value,
    links: Value,
    hints: Value,
    detail: Value,
    grant: Option<grants::Draft>,
    characters: Value,
    scope: String,
}

fn primary(name: &'static str, action: &str) -> Node {
    command(name, action).class("primary")
}
fn secret(title: &'static str, key: &str) -> Node {
    labelled(title, field("password", key, ""))
}
fn local_time(value: &str) -> Node {
    text("timestamp", value).class("local-time")
}
fn invite_access(scope: &str, hold: bool, hours: Option<u64>) -> Node {
    if let Some(n) = hours {
        let access = if hold {
            "Shared documents only until transcripts are granted."
        } else {
            "Shared documents and transcripts."
        };
        return text(
            "small",
            format!(
                "Guest for {n} hours from acceptance. {access} No recordings or transcript downloads. For visitors who are new to this workspace."
            ),
        );
    }
    caption(
        "small",
        match scope {
            WORKSPACE_ONLY => "Workspace library only. No campaigns are included.",
            "" => "The role applies to all current and future campaigns.",
            _ if hold => "Shared notes, handouts and knowledge. No session access until granted.",
            _ => {
                "Shared campaign material and all current and future sessions, subject to the member’s role."
            }
        },
    )
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn short(v: &str) -> String {
    v.chars().take(8).collect()
}
fn options(v: &[&str]) -> Vec<(String, String)> {
    v.iter().map(|s| (s.to_string(), s.to_string())).collect()
}

impl App {
    pub(crate) fn accounts_start(&mut self, mut boot: Value) {
        if let Value::String(origin) = boot["origin"].take() {
            self.accounts.origin = origin;
        }
        self.accounts.base = format!("{}{}", self.accounts.origin, s(&boot, "base"));
        self.accounts.secure = boot["secure"] == true;
        if self.demo {
            return;
        }
        if boot["authenticated"] == true
            && s(&boot, "invite").is_empty()
            && s(&boot, "mic").is_empty()
        {
            self.accounts.preferred = s(&boot["selection"], "workspace").into();
            self.accounts.preferred_session = s(&boot["selection"], "session").into();
        }
        if let [wid, cid, sid, room] = s(&boot, "mic").split('/').collect::<Vec<_>>().as_slice()
            && [wid, cid, sid, room]
                .iter()
                .all(|key| uuid::Uuid::parse_str(key).is_ok_and(|uuid| uuid.to_string() == **key))
        {
            self.accounts.preferred = (*wid).into();
            self.accounts.mic = Some((format!("{cid}/{sid}"), (*room).into()));
        }
        self.accounts.billing.returning =
            boot["returnPlan"] == true && self.initial_route == "preferences";
        self.accounts.qr = boot["qr"] == true;
        self.accounts.settings = boot["account"] == true;
        self.accounts.invite = invitation(s(&boot, "invite"), &self.accounts.base)
            .unwrap_or_default()
            .into();
        self.effect(json!({"kind":"a:connect","find":boot["authenticated"]!=true && s(&boot,"signin").is_empty() && !self.accounts.invite.is_empty()}));
        if boot["authenticated"] == true {
            self.fetch_spaces();
            return;
        }
        self.request("a:policy", "GET", "/registration", Value::Null);
        if self.accounts.secure {
            self.request("a:providers", "GET", "/browser/providers", Value::Null);
        }
        let code = s(&boot, "signin");
        if !code.is_empty() {
            let verifier = s(&boot, "verifier");
            if code == "unlinked" {
                self.notice = "Sign in with your password and link this provider first.".into();
            } else if invitation(code, "").is_none() || verifier.is_empty() {
                self.notice = "Sign-in expired. Please try again.".into();
            } else {
                self.request(
                    "a:login",
                    "POST",
                    "/browser/exchange",
                    json!({"method":"oauth","code":code,"verifier":verifier}),
                );
            }
        }
    }
    fn fetch_spaces(&mut self) {
        self.request("a:spaces", "GET", "/workspaces", Value::Null);
    }
    pub(crate) fn accounts_login(&self) -> Node {
        let a = &self.accounts;
        let mut gate = node("main").key("gate");
        let mut form = node("form").key("login").class("card");
        if a.forgotten && a.recovery && !self.demo {
            form = form.child(caption("h1", "Reset password"));
            form = if a.resetting {
                form.child(caption("p", "If you have a verified email address, check it for a code. Codes expire in 15 minutes."))
                    .child(secret("Reset code", "reset-code"))
                    .child(labelled("New password (12 to 512 bytes)",field("password","next","").class("new-password")))
                    .child(labelled("Repeat new password",field("password","again","").class("new-password")))
                    .child(caption("small", "This signs out every device. Linked providers and your authenticator stay enabled."))
                    .child(primary("Change password and sign out", "a:reset"))
            } else {
                form.child(labelled(
                    "Username",
                    field("textinput", "username", self.get("username")),
                ))
                .child(primary("Send reset code", "a:request-reset"))
                .child(command("I have a code", "a:enter-reset"))
            };
            return gate.child(form.child(command("Back to sign in", "a:signin")));
        }
        if self.demo {
            gate = gate.child(group(
                "intro",
                vec![
                    caption("p", "A sample campaign").class("kicker"),
                    caption("h1", "The Lantern Coast"),
                    caption("p", "The last ferry slips out of Glass Harbour. Above you, the lighthouse goes dark."),
                    caption("p", "Pick up the party’s trail in the transcript, inspect the harbour chart and trace the clues on the graph."),
                ],
            ));
            form = form
                .child(caption("h2", "Try the demo"))
                .child(caption("p", "Use demo for both fields."));
        } else {
            if !a.invite.is_empty() {
                gate = gate.child(row(vec![
                    caption("p", "Sign in or register to review your invitation."),
                    command("Dismiss", "a:forget"),
                ]));
            }
            form = form
                .child(caption("p", "PWQ Server").class("kicker"))
                .child(caption(
                    "h1",
                    if a.registering {
                        "Create account"
                    } else {
                        "Your campaign library"
                    },
                ));
        }
        let mut username = labelled(
            "Username",
            field("textinput", "username", self.get("username")),
        );
        let mut password = labelled(
            "Password",
            field("password", "password", "").class(if a.registering {
                "new-password"
            } else {
                ""
            }),
        );
        if a.invalid_username {
            username = username.child(
                caption("small", "Use 2–80 letters (A–Z), digits or @ . _ -").class("field-error"),
            );
        }
        if a.registering {
            password = password.child(
                caption("small", "Use a password of 12 to 512 bytes.").class(
                    if a.invalid_password {
                        "field-error"
                    } else {
                        ""
                    },
                ),
            );
        }
        form = form.child(username).child(password);
        if self.demo {
            form = form.child(primary("Sign in", "a:login")).child(caption("small", "Edits stay in this tab. The campaign resets every 30 minutes, on the hour and half hour."));
        } else {
            if a.factor && !a.registering {
                form = form.child(secret(
                    "Authenticator or recovery code (optional)",
                    "factor",
                ));
            }
            form = form.child(if a.registering {
                primary("Create account", "a:register")
            } else {
                primary("Sign in", "a:login")
            });
            if a.recovery && !a.registering {
                form = form.child(command("Forgot password?", "a:forgot"));
            }
            if a.secure {
                form = form.child(caption("p", "Or continue with").class("separator"));
                let enabled = arr(&a.providers, "enabled");
                for (id, label) in [
                    ("google", "Sign in with Google"),
                    ("discord", "Sign in with Discord"),
                    ("facebook", "Sign in with Facebook"),
                    ("oidc", "Single sign-on"),
                    ("qr", "QR login"),
                ] {
                    if id == "qr" || enabled.iter().any(|item| item == id) {
                        form = form
                            .child(command(label, format!("a:provider:{id}")).class("provider"));
                    }
                }
                form = form.child(caption(
                    "small",
                    "QR login needs a second device already signed in to PWQ.",
                ));
            }
            if a.registering {
                form = form.child(group(
                    "signup",
                    vec![
                        caption("span", "Already have an account?"),
                        command("Sign in", "a:signin"),
                    ],
                ));
            } else if a.optional || !a.invite.is_empty() {
                form = form.child(group(
                    "signup",
                    vec![
                        caption("span", "Don't have an account?"),
                        command("Sign up", "a:signup"),
                    ],
                ));
            }
        }
        gate.child(form)
    }
    fn login(&mut self, register: bool) {
        let username = self.get("username").trim().to_owned();
        let password = self.fields.remove("password").unwrap_or_default();
        let factor = self.fields.remove("factor").unwrap_or_default();
        if self.demo {
            if username == "demo" && password == "demo" {
                self.enter_demo()
            } else {
                self.notice = "Use demo for both the username and the password.".into()
            }
            return;
        }
        if register {
            self.accounts.invalid_username = !(2..=80).contains(&username.len())
                || !username
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"@._-".contains(&c));
            self.accounts.invalid_password = !(12..=512).contains(&password.len());
            if self.accounts.invalid_username || self.accounts.invalid_password {
                self.notice = "Check the highlighted fields to create your account.".into();
                return;
            }
        }
        if username.is_empty() || password.is_empty() {
            self.notice = "Enter a username and password.".into();
            return;
        }
        let mut data = json!({"username":username,"password":password});
        if !register && !factor.is_empty() {
            data["factor"] = json!(factor.trim());
        }
        if register {
            if !self.accounts.invite.is_empty() {
                data["invitation"] = json!(self.accounts.invite);
                data["defer_join"] = json!(true);
            } else if !self.accounts.optional {
                self.notice = "Open an invitation link to sign up.".into();
                return;
            }
        }
        self.request(
            "a:login",
            "POST",
            if register { "/register" } else { "/login" },
            data,
        );
    }
    fn remember_invite(&mut self, code: String) {
        self.effect(json!({"kind":"a:invite","code":code}));
        self.accounts.bridge.pending = None;
        self.accounts.invite = code;
        self.accounts.review = Value::Null;
    }
    fn review_invite(&mut self) {
        if !self.accounts.invite.is_empty() {
            self.request(
                "a:preview",
                "POST",
                "/join/preview",
                json!({"invitation":self.accounts.invite}),
            );
        }
    }
    fn logged_in(&mut self, data: &Value, qr: bool) {
        if self.logged_in || s(data, "token").is_empty() {
            return;
        }
        self.close();
        self.accounts.forgotten = false;
        self.accounts.resetting = false;
        self.logged_in = true;
        self.accounts.qr = qr;
        self.accounts.proof.clear();
        self.effect(json!({"kind":"a:qr-flag","qr":qr}));
        self.effect(json!({"kind":"login","token":data["token"]}));
        self.fetch_spaces();
    }
    fn proof(&mut self, value: &str) {
        if self.logged_in || self.modal != "a:authorization" {
            return;
        }
        let Ok(data) = serde_json::from_str::<Value>(value) else {
            return;
        };
        if data["attempt"] != self.accounts.attempt {
            return;
        }
        self.accounts.proof = s(&data, "verifier").to_owned();
        let key = &self.accounts.provider;
        let attempt = self.accounts.attempt;
        if key == "qr" {
            self.request(
                &format!("a:qr:{attempt}"),
                "POST",
                "/browser/qr",
                json!({"challenge":data["challenge"],"origin":self.accounts.origin}),
            );
        } else if provider(key).is_some() {
            self.request(
                &format!("a:oauth:{attempt}"),
                "POST",
                &format!("/browser/oauth/{key}"),
                json!({"challenge":data["challenge"]}),
            );
        }
    }
    fn auth_reply(&mut self, tag: &str, data: &Value) {
        if self.modal != "a:authorization"
            || self.logged_in
            || tag.rsplit(':').next().and_then(|v| v.parse::<u64>().ok())
                != Some(self.accounts.attempt)
        {
            return;
        }
        if tag.starts_with("a:oauth:") {
            self.effect(
                json!({"kind":"a:redirect","url":data["url"],"verifier":self.accounts.proof}),
            );
        } else {
            if tag.starts_with("a:qr:") {
                self.accounts.qr_id = s(data, "id").into();
                self.effect(json!({"kind":"a:qr","width":data["width"],"pixels":data["pixels"],"id":data["id"]}));
            } else if data["pending"] != true {
                self.logged_in(data, true);
                return;
            }
            self.effect(json!({"kind":"a:poll","id":self.accounts.qr_id}));
        }
    }
}

#[cfg(test)]
mod tests;
