//! Authorise exactly one saved creation for review by the active Foundry GM.
//! No player credentials, arbitrary payloads or dynamic server-side connections.
use super::*;
use ring::{digest, hmac};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    workspace: Uuid,
    campaign: Uuid,
    relay_url: String,
    world: String,
    secret: String,
}
static BINDINGS: OnceLock<Vec<Binding>> = OnceLock::new();
const CONFIG: &str = "Check PWQ_WIZARD_BINDINGS. Each campaign and relay world needs a unique signing secret and an approved HTTPS relay.";
const OFFLINE: ApiError = ApiError(
    StatusCode::BAD_GATEWAY,
    "Foundry approval unavailable. Check the managed relay and its version.",
);

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|v| v.is_ascii_digit() || matches!(v, b'a'..=b'f'))
}

fn parse(raw: &str, origins: &[String]) -> Result<Vec<Binding>, &'static str> {
    let rows: Vec<Binding> =
        serde_json::from_str(if raw.is_empty() { "[]" } else { raw }).map_err(|_| CONFIG)?;
    for (i, b) in rows.iter().enumerate() {
        if !allowed(origins, &b.relay_url)
            || b.world.is_empty()
            || !hex(&b.secret, 64)
            || rows[..i].iter().any(|prev| {
                (prev.workspace == b.workspace && prev.campaign == b.campaign)
                    || (prev.relay_url == b.relay_url && prev.world == b.world)
                    || prev.secret == b.secret
            })
        {
            return Err(CONFIG);
        }
    }
    Ok(rows)
}

pub(super) fn configure(origins: &[String]) -> Result<(), &'static str> {
    let bindings = parse(
        &env::var("PWQ_WIZARD_BINDINGS").unwrap_or_default(),
        origins,
    )?;
    BINDINGS.set(bindings).map_err(|_| CONFIG)
}

pub(super) enum Issuer {
    Managed(&'static Control, Uuid),
    Local(&'static str),
}
pub(super) fn issuer(wid: Uuid, cid: Uuid, p: &Preset) -> Option<Issuer> {
    if let Some(payer) = p.payer {
        return Some(Issuer::Managed(CONTROL.get()?, payer));
    }
    BINDINGS
        .get()?
        .iter()
        .find(|b| {
            b.workspace == wid
                && b.campaign == cid
                && b.world == p.world
                && b.relay_url == p.relay_url
        })
        .map(|b| Issuer::Local(&b.secret))
}

fn now() -> ApiResult<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| OFFLINE)?
        .as_secs())
}
pub(super) fn encode(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            write!(s, "{b:02x}").expect("hex");
            s
        })
}

impl Issuer {
    pub(super) async fn issue(
        &self,
        wid: Uuid,
        cid: Uuid,
        p: &Preset,
        draft: &Value,
    ) -> ApiResult<Value> {
        let wire = format!(r#"{{"op":"wizard","draft":{draft}}}"#);
        if wire.len()
            > if draft.get("game_notices").is_some() {
                196608
            } else {
                32768
            }
        {
            return Err(INVALID);
        }
        self.sign(wid, cid, p, wire, false).await
    }

    pub(super) async fn sign(
        &self,
        wid: Uuid,
        cid: Uuid,
        p: &Preset,
        wire: String,
        catalogue: bool,
    ) -> ApiResult<Value> {
        let purpose = if catalogue { "catalogue" } else { "wizard" };
        let digest = encode(digest::digest(&digest::SHA256, wire.as_bytes()).as_ref());
        let ticket = match self {
            Self::Local(secret) => {
                let expires = now()? + 30;
                let nonce = Uuid::new_v4().simple().to_string();
                let input = format!("pwq-{purpose}-v1:{}:{expires}:{nonce}:{digest}", p.world);
                let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
                let proof = encode(hmac::sign(&key, input.as_bytes()).as_ref());
                json!({"world":p.world,"proof":proof,"expires":expires,"nonce":nonce,"digest":digest})
            }
            Self::Managed(service, payer) => {
                let mut request = json!({"workspace":wid,"campaign":cid,"payer":payer,"relay_url":p.relay_url,
                    "world":p.world,"revision":p.revision,"digest":digest});
                if catalogue {
                    request["catalogue"] = json!(true);
                }
                let answer = service.wizard(&request).await?;
                let expires = answer["expires"].as_u64().ok_or(OFFLINE)?;
                let time = now()?;
                if answer["world"] != p.world
                    || answer["digest"] != digest
                    || expires <= time
                    || expires > time + 60
                    || !hex(answer["nonce"].as_str().unwrap_or_default(), 32)
                    || !hex(answer["proof"].as_str().unwrap_or_default(), 64)
                {
                    return Err(OFFLINE);
                }
                json!({"world":p.world,"proof":answer["proof"],"expires":expires,"nonce":answer["nonce"],"digest":digest})
            }
        };
        Ok(json!({"ticket":ticket,"wire":wire}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_keys_require_unique_pinned_destinations() {
        let origins = vec!["https://relay.example".into()];
        let row = json!({"workspace":Uuid::new_v4(),"campaign":Uuid::new_v4(),"relay_url":origins[0],"world":"coast","secret":"a".repeat(64)});
        assert!(parse(&json!([row]).to_string(), &origins).is_ok());
        assert!(parse(&json!([row, row]).to_string(), &origins).is_err());
        assert!(parse(&json!([row]).to_string(), &[]).is_err());
    }
}
