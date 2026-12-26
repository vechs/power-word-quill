//! Provider credentials and upstream access tokens never leave PWQ Server.
use super::*;
use openidconnect::{
    AuthType, AuthorizationCode, ClientId, ClientSecret, IssuerUrl, Nonce, PkceCodeVerifier,
    RedirectUrl, TokenResponse, core::*,
};

#[derive(Clone, Deserialize, Serialize)]
struct GroupClaims {
    #[serde(default)]
    groups: Value,
}
impl std::fmt::Debug for GroupClaims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupClaims(redacted)")
    }
}
impl openidconnect::AdditionalClaims for GroupClaims {}

type Fields = openidconnect::IdTokenFields<
    GroupClaims,
    openidconnect::EmptyExtraTokenFields,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJwsSigningAlgorithm,
>;
type Client = openidconnect::Client<
    GroupClaims,
    CoreAuthDisplay,
    CoreGenderClaim,
    CoreJweContentEncryptionAlgorithm,
    CoreJsonWebKey,
    CoreAuthPrompt,
    openidconnect::StandardErrorResponse<CoreErrorResponseType>,
    openidconnect::StandardTokenResponse<Fields, CoreTokenType>,
    CoreTokenIntrospectionResponse,
    CoreRevocableToken,
    CoreRevocationErrorResponse,
    openidconnect::EndpointSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointNotSet,
    openidconnect::EndpointMaybeSet,
    openidconnect::EndpointMaybeSet,
>;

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
        if client.is_empty() || secret.is_empty() || url.path() != "/" {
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
            redirect: format!("{url}api/v1/oauth/callback/{name}"),
        })
    }

    // Keep identity namespaces distinct when a host changes IdP or client registration.
    pub(super) fn binding(&self) -> String {
        B64.encode(digest(
            &json!([self.name, self.issuer, self.client, self.redirect]).to_string(),
        ))
    }

    async fn discover(&self) -> ApiResult<CoreProviderMetadata> {
        CoreProviderMetadata::discover_async(
            IssuerUrl::new(self.issuer.clone()).map_err(|_| INVALID)?,
            &http()?,
        )
        .await
        .map_err(|_| BUSY)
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
            _ => (
                self.discover()
                    .await?
                    .authorization_endpoint()
                    .url()
                    .clone(),
                "openid",
            ),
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

    async fn openid(
        &self,
        code: &str,
        verifier: &str,
        state: &str,
    ) -> ApiResult<(String, Value, i64)> {
        let metadata = self.discover().await?;
        let post = metadata
            .token_endpoint_auth_methods_supported()
            .is_some_and(|methods| {
                use openidconnect::core::CoreClientAuthMethod::*;
                !methods.contains(&ClientSecretBasic) && methods.contains(&ClientSecretPost)
            });
        let client = Client::from_provider_metadata(
            metadata,
            ClientId::new(self.client.clone()),
            Some(ClientSecret::new(self.secret.clone())),
        )
        .set_auth_type(if post {
            AuthType::RequestBody
        } else {
            AuthType::BasicAuth
        })
        .set_redirect_uri(RedirectUrl::new(self.redirect.clone()).map_err(|_| INVALID)?);
        let result = client
            .exchange_code(AuthorizationCode::new(code.to_owned()))
            .map_err(|_| INVALID)?
            .set_pkce_verifier(PkceCodeVerifier::new(verifier.to_owned()))
            .request_async(&http()?)
            .await
            .map_err(|_| UNAUTH)?;
        let token = result.id_token().ok_or(UNAUTH)?;
        let claims = token
            .claims(&client.id_token_verifier(), &Nonce::new(nonce(state)))
            .map_err(|_| UNAUTH)?;
        Ok((
            claims.subject().as_str().to_owned(),
            claims.additional_claims().groups.clone(),
            claims.expiration().timestamp(),
        ))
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
        let data = read_json(
            http.post(endpoint)
                .header("Accept", "application/json")
                .form(&fields),
        )
        .await?;
        let token = data["access_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or(UNAUTH)?;
        let record = read_json(http.get(profile).bearer_auth(token)).await?;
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
