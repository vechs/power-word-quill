//! The configured private service enforces managed hosting eligibility.
//! Public servers never store the GM registration secret.
use super::*;
const OFFLINE: ApiError = ApiError(StatusCode::BAD_GATEWAY, "Managed relay is unavailable.");

pub(super) struct Control {
    target: String,
    token: String,
    client: reqwest::Client,
}

impl Control {
    pub(super) fn configured() -> Result<Option<Self>, &'static str> {
        let origin = env::var("PWQ_MANAGED_RELAY_ORIGIN").unwrap_or_default();
        let token = env::var("PWQ_MANAGED_RELAY_TOKEN").unwrap_or_default();
        let origin = origin.trim_end_matches('/');
        if origin.is_empty() && token.is_empty() {
            return Ok(None);
        }
        let loopback = url::Url::parse(origin).is_ok_and(|u| {
            u.scheme() == "http"
                && u.origin().ascii_serialization() == origin
                && matches!(u.host_str(), Some("127.0.0.1" | "[::1]"))
        });
        if (!endpoint(origin) && !loopback)
            || token.len() < 32
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(
                "Set a secure PWQ_MANAGED_RELAY_ORIGIN and PWQ_MANAGED_RELAY_TOKEN together",
            );
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|_| "Cannot initialise managed relay service")?;
        Ok(Some(Self {
            target: format!("{origin}/internal/relay"),
            token,
            client,
        }))
    }
    pub(super) async fn wizard(&self, request: &Value) -> ApiResult<Value> {
        let response = self
            .client
            .post(format!("{}/wizard", self.target))
            .bearer_auth(&self.token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(request.to_string())
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        if response.status() == StatusCode::FORBIDDEN {
            return Err(DENIED);
        }
        if !response.status().is_success() {
            return Err(OFFLINE);
        }
        serde_json::from_slice(&read_limited(response).await?).map_err(|_| OFFLINE)
    }
    pub(super) async fn apply(
        &self,
        wid: Uuid,
        cid: Uuid,
        user: Uuid,
        result: &mut Preset,
    ) -> ApiResult<Option<String>> {
        let body = json!({"payer":user,"workspace":wid,"campaign":cid,"world":result.world,
            "foundry_origin":result.foundry_origin,"shared":result.shared,"base":result.revision-1});
        let response = self
            .client
            .post(&self.target)
            .bearer_auth(&self.token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| OFFLINE)?;
        if response.status().is_client_error() {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "Managed relay unavailable for this account or campaign.",
            ));
        }
        if !response.status().is_success() {
            return Err(OFFLINE);
        }
        if result.world.is_empty() {
            return Ok(None);
        }
        let bytes = read_limited(response).await?;
        #[derive(Deserialize)]
        struct Reply {
            relay_url: String,
            world: String,
            gm_secret: String,
        }
        let reply: Reply = serde_json::from_slice(&bytes).map_err(|_| OFFLINE)?;
        if !endpoint(&reply.relay_url)
            || reply.world != result.world
            || reply.gm_secret.len() != 64
            || !reply
                .gm_secret
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(OFFLINE);
        }
        result.relay_url = reply.relay_url;
        Ok(Some(reply.gm_secret))
    }
}

async fn read_limited(mut response: reqwest::Response) -> ApiResult<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if bytes.len() + chunk.len() > 8192 {
            return Err(OFFLINE);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
