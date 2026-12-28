//! Provider credentials and upstream access tokens never leave PWQ Server.
use super::*;
mod oidc;

pub(super) struct Identity {
    pub subject: String,
    pub groups: Value,
    pub expiry: i64,
}

pub(super) const PROVIDERS: [&str; 4] = ["discord", "google", "facebook", "oidc"];

pub(super) fn label(name: &str) -> &'static str {
    match name {
        "discord" => "Discord",
        "google" => "Google",
        "facebook" => "Facebook",
        _ => "Single sign-on",
    }
}

pub(super) struct Provider {
    name: &'static str,
    issuer: String,
    client: String,
    secret: String,
    redirect: String,
}

fn https(value: &str) -> Option<Url> {
    let url = Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

fn http() -> ApiResult<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent("Power-Word-Quill")
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| BUSY)
}

impl Provider {
    pub(super) fn configured(name: &str) -> Option<Self> {
        let name = PROVIDERS.into_iter().find(|&n| n == name)?;
        let prefix = format!("PWQ_{}", name.to_ascii_uppercase());
        let client = env::var(format!("{prefix}_CLIENT_ID")).ok()?;
        let secret = env::var(format!("{prefix}_CLIENT_SECRET")).ok()?;
        let url = https(&env::var("PWQ_PUBLIC_ORIGIN").ok()?)?;
        if client.trim().is_empty() || secret.trim().is_empty() || url.path() != "/" {
            return None;
        }
        let issuer = match name {
            "google" => "https://accounts.google.com".into(),
            "oidc" => {
                let value = env::var("PWQ_OIDC_ISSUER").ok()?;
                https(&value)?;
                value
            }
            "facebook" => "https://www.facebook.com".into(),
            _ => "https://discord.com".into(),
        };
        Some(Self {
            name,
            client,
            issuer,
            secret,
            redirect: format!(
                "{}{}/api/v1/oauth/callback/{name}",
                url.origin().ascii_serialization(),
                crate::portal::base()
            ),
        })
    }

    // Keep identity namespaces distinct when a host changes IdP or client registration.
    pub(super) fn binding(&self) -> String {
        B64.encode(digest(
            &json!([self.name, self.issuer, self.client, self.redirect]).to_string(),
        ))
    }

    pub(super) async fn authorize(&self, state: &str, verifier: &str) -> ApiResult<Url> {
        let (mut url, scope) = match self.name {
            "discord" => (
                Url::parse("https://discord.com/oauth2/authorize").map_err(|_| INVALID)?,
                "identify",
            ),
            "facebook" => (
                Url::parse("https://www.facebook.com/dialog/oauth").map_err(|_| INVALID)?,
                "public_profile",
            ),
            _ => (self.authorization_endpoint().await?, "openid"),
        };
        if url.scheme() != "https" {
            return Err(INVALID);
        }
        url.query_pairs_mut()
            .append_pair("client_id", &self.client)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect)
            .append_pair("scope", scope)
            .append_pair("state", state);
        if self.name != "facebook" {
            url.query_pairs_mut()
                .append_pair("code_challenge", &B64.encode(digest(verifier)))
                .append_pair("code_challenge_method", "S256");
        }
        if self.name == "discord" {
            url.query_pairs_mut().append_pair("prompt", "consent");
        }
        if matches!(self.name, "oidc" | "google") {
            url.query_pairs_mut().append_pair("nonce", &nonce(state));
        }
        Ok(url)
    }

    pub(super) async fn identify(
        &self,
        code: &str,
        verifier: &str,
        state: &str,
    ) -> ApiResult<Identity> {
        let (subject, groups, expiry) = match self.name {
            "discord" | "facebook" => (self.social(code, verifier).await?, Value::Null, 0),
            _ => self.openid(code, verifier, state).await?,
        };
        if subject.is_empty() || subject.len() > 255 {
            return Err(UNAUTH);
        }
        Ok(Identity {
            subject: format!("{}:{subject}", self.binding()),
            groups,
            expiry,
        })
    }

    async fn social(&self, code: &str, verifier: &str) -> ApiResult<String> {
        let (endpoint, profile) = if self.name == "discord" {
            (
                "https://discord.com/api/oauth2/token",
                "https://discord.com/api/users/@me",
            )
        } else {
            (
                "https://graph.facebook.com/oauth/access_token",
                "https://graph.facebook.com/me?fields=id",
            )
        };
        let http = http()?;
        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("client_id", self.client.as_str()),
            ("client_secret", &self.secret),
            ("code", code),
            ("redirect_uri", &self.redirect),
        ];
        if self.name == "discord" {
            fields.push(("code_verifier", verifier));
        }
        let data: Value = read_json(
            http.post(endpoint)
                .header("Accept", "application/json")
                .form(&fields),
        )
        .await?;
        let token = data["access_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or(UNAUTH)?;
        let record: Value = read_json(http.get(profile).bearer_auth(token)).await?;
        record["id"]
            .as_str()
            .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_owned)
            .ok_or(UNAUTH)
    }
}

fn nonce(state: &str) -> String {
    B64.encode(digest(&format!("pwq-oidc:{state}")))
}
