//! Only the operator can select an endpoint. Pin approved addresses on the
//! actual client, with redirects, ambient proxies and automatic retries off.
use super::*;
use std::net::IpAddr;
use url::Url;

#[derive(Clone, Copy, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Discord,
    Webhook,
    Loopback,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    workspace: Uuid,
    campaign: Uuid,
    label: String,
    kind: Kind,
    url: String,
}

pub(super) struct Destination {
    pub scope: (Uuid, Uuid),
    pub id: Uuid,
    label: String,
    kind: Kind,
    url: Url,
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(addr) => {
            let [a, b, c, d] = addr.octets();
            !(addr.is_private()
                || addr.is_loopback()
                || addr.is_link_local()
                || addr.is_documentation()
                || [a, b, c, d] == [168, 63, 129, 16]
                || a == 0
                || a >= 224
                || matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
                ))
        }
        IpAddr::V6(addr) => {
            let [a, b, ..] = addr.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, _)
                )
        }
    }
}

impl Config {
    fn check(self) -> Option<Destination> {
        let url = Url::parse(&self.url).ok()?;
        if self.workspace.is_nil()
            || self.campaign.is_nil()
            || self.label.trim().is_empty()
            || self.label.len() > 80
            || self.label.chars().any(char::is_control)
            || self.url.len() > 2048
            || url.as_str() != self.url
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        match self.kind {
            Kind::Loopback => {
                if url.scheme() != "http"
                    || url.host_str() != Some("127.0.0.1")
                    || url.port()? < 1024
                    || url.path() != "/pwq-extension-test"
                {
                    return None;
                }
            }
            Kind::Discord | Kind::Webhook => {
                if url.scheme() != "https" || url.port().is_some() || !url.domain()?.contains('.') {
                    return None;
                }
                if self.kind == Kind::Discord {
                    let (channel, token) =
                        url.path().strip_prefix("/api/webhooks/")?.split_once('/')?;
                    if url.domain()? != "discord.com"
                        || channel.is_empty()
                        || !channel.bytes().all(|b| b.is_ascii_digit())
                        || token.is_empty()
                        || !token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                    {
                        return None;
                    }
                }
            }
        }
        let scope = (self.workspace, self.campaign);
        // Any endpoint or template change invalidates the earlier preview.
        let previews = EVENTS.map(|event| payload(self.kind, event));
        let hash =
            auth::digest(&json!([scope, self.label, self.kind, self.url, previews]).to_string());
        let id = Uuid::from_slice(&hash[..16]).ok()?;
        Some(Destination {
            scope,
            id,
            label: self.label,
            kind: self.kind,
            url,
        })
    }
}

pub(super) fn load() -> Result<Vec<Destination>, &'static str> {
    const ERROR: &str = "Invalid extension destination file";
    let Some(path) = env::var_os("PWQ_EXTENSIONS_FILE") else {
        return Ok(Vec::new());
    };
    use std::io::Read;
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| ERROR)?
        .take(256 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|_| ERROR)?;
    if data.len() > 256 * 1024 {
        return Err(ERROR);
    }
    let items: Vec<Config> = serde_json::from_slice(&data).map_err(|_| ERROR)?;
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .map(|item| {
            let endpoint = item.check().ok_or(ERROR)?;
            if !seen.insert((endpoint.scope, endpoint.label.to_lowercase())) {
                return Err(ERROR);
            }
            Ok(endpoint)
        })
        .collect()
}

fn payload(kind: Kind, event: &str) -> Option<Value> {
    let message = match event {
        "session_reminder" => "Your next session is coming up.",
        "session_start" => "The session is starting.",
        "session_cancelled" => "The session has been cancelled.",
        "recap_ready" => "The session recap is ready.",
        _ => return None,
    };
    Some(if kind == Kind::Discord {
        json!({"content":message,"allowed_mentions":{"parse":[]}})
    } else {
        json!({"version":1,"event":event,"message":message})
    })
}

impl Destination {
    pub(super) fn view(&self) -> Value {
        let events = EVENTS
            .iter()
            .map(|event| (event.to_string(), payload(self.kind, event)))
            .collect::<std::collections::BTreeMap<_, _>>();
        json!({"id":self.id,"label":self.label,"kind":self.kind,"events":events})
    }

    pub(super) async fn client(&self) -> Option<reqwest::Client> {
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .timeout(Duration::from_secs(5));
        if self.kind != Kind::Loopback {
            let host = self.url.domain()?;
            let addresses = timeout(Duration::from_secs(3), tokio::net::lookup_host((host, 443)))
                .await
                .ok()?
                .ok()?
                .collect::<Vec<_>>();
            if addresses.is_empty() || !addresses.iter().all(|address| public(address.ip())) {
                return None;
            }
            builder = builder.https_only(true).resolve_to_addrs(host, &addresses);
        }
        builder.build().ok()
    }

    pub(super) async fn deliver(&self, client: reqwest::Client, event: &str) -> bool {
        let Some(body) = payload(self.kind, event) else {
            return false;
        };
        client
            .post(self.url.clone())
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(kind: Kind, url: &str) -> Config {
        Config {
            kind,
            url: url.to_owned(),
            workspace: Uuid::from_u128(1),
            campaign: Uuid::from_u128(2),
            label: "Announcement".into(),
        }
    }

    #[test]
    fn private_addresses_and_ambiguous_operator_targets_are_rejected() {
        for addr in [
            "::1",
            "fc00::1",
            "::ffff:127.0.0.1",
            "2001:db8::1",
            "2002:7f00::1",
            "fe80::1",
            "169.254.169.254",
            "127.0.0.1",
            "224.0.0.1",
            "10.0.0.1",
            "192.168.1.1",
            "172.16.4.6",
            "100.64.0.1",
            "0.0.0.0",
            "168.63.129.16",
        ] {
            assert!(!public(addr.parse().expect("literal IP")));
        }
        for url in [
            "https://127.0.0.1/path",
            "https://user@hooks.example/path",
            "https://hooks.example/path?token=sample",
            "http://hooks.example/path",
            "https://hooks.example:444/path",
            "https://hooks.example/path#fragment",
            "https://[::1]/path",
            "https://localhost/path",
        ] {
            assert!(config(Kind::Webhook, url).check().is_none());
        }
        for url in [
            "http://127.0.0.1:80/pwq-extension-test",
            "http://localhost:9000/pwq-extension-test",
            "http://127.0.0.1:9000/anything",
        ] {
            assert!(config(Kind::Loopback, url).check().is_none());
        }
        assert!(
            config(Kind::Webhook, "https://hooks.example/path")
                .check()
                .is_some()
        );
    }

    #[test]
    fn discord_preview_is_exact_and_credential_free() {
        let a = config(
            Kind::Discord,
            "https://discord.com/api/webhooks/123/secret_fixture",
        )
        .check()
        .expect("fixture");
        let b = config(
            Kind::Discord,
            "https://discord.com/api/webhooks/123/changed_fixture",
        )
        .check()
        .expect("fixture");
        assert_ne!(a.id, b.id);
        assert!(
            config(
                Kind::Discord,
                "https://hooks.example/api/webhooks/123/secret_fixture"
            )
            .check()
            .is_none()
        );
        let view = a.view();
        assert!(!view.to_string().contains("secret_fixture"));
        assert!(!view.to_string().contains("discord.com"));
        for event in EVENTS {
            let body = &view["events"][event];
            assert_eq!(body["allowed_mentions"], json!({"parse":[]}));
            assert_eq!(body.as_object().expect("body").len(), 2);
            assert!(!body["content"].as_str().expect("text").contains('@'));
        }
        assert!(payload(Kind::Discord, "custom").is_none());
    }
}
