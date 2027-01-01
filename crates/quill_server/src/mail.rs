//! Optional, explicit invitation delivery. Never log recipient, body, SMTP
//! responses or transport errors, which may contain private envelope data.
use crate::{ApiResult, INVALID, security};
use lettre::{
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    transport::smtp::authentication::Credentials,
};
use quill_config as env;
use std::{net::IpAddr, time::Duration};
use tokio::{sync::Semaphore, time::timeout};

type Transport = AsyncSmtpTransport<Tokio1Executor>;
const DEADLINE: Duration = Duration::from_secs(8);

pub(super) struct Mailer {
    transport: Transport,
    from: Address,
    origin: String,
    slots: Semaphore,
}

// Parse exactly one bare mailbox. Keep display names and lists out of the
// envelope and reject controls before passing anything to the mail builder.
pub(super) fn address(raw: &str) -> ApiResult<Address> {
    if raw.len() > 254
        || raw.contains([',', ';', '<', '>'])
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(INVALID);
    }
    raw.parse().map_err(|_| INVALID)
}

impl Mailer {
    pub(super) fn configured() -> Result<Option<Self>, &'static str> {
        Self::from_settings(|key| env::var(key).unwrap_or_default())
    }

    fn from_settings(read: impl Fn(&str) -> String) -> Result<Option<Self>, &'static str> {
        let host = read("PWQ_SMTP_HOST");
        if host.is_empty() {
            return Ok(None);
        }
        let origin = format!(
            "{}{}",
            security::public_origin(&read("PWQ_PUBLIC_ORIGIN"))?,
            crate::portal::parse_base(&read("PWQ_BASE_PATH"))?
        );
        let from =
            address(&read("PWQ_SMTP_FROM")).map_err(|_| "Set a valid PWQ_SMTP_FROM address")?;
        let port = match read("PWQ_SMTP_PORT").as_str() {
            "" => 587,
            p => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or("Invalid PWQ_SMTP_PORT")?,
        };
        let username = read("PWQ_SMTP_USERNAME");
        let password = read("PWQ_SMTP_PASSWORD");
        if username.is_empty() != password.is_empty() {
            return Err("Set PWQ_SMTP_USERNAME and PWQ_SMTP_PASSWORD together");
        }
        let ip = host.parse::<IpAddr>().ok();
        if ip.is_none()
            && (!host.is_ascii()
                || host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }))
        {
            return Err("Invalid PWQ_SMTP_HOST");
        }
        let mut builder = match read("PWQ_SMTP_SECURITY").as_str() {
            "" | "starttls" => {
                Transport::starttls_relay(&host).map_err(|_| "SMTP TLS configuration failed")?
            }
            "tls" => Transport::relay(&host).map_err(|_| "SMTP TLS configuration failed")?,
            // Only the disposable local test sink can use plaintext.
            "loopback" if username.is_empty() && ip.is_some_and(|a| a.is_loopback()) => {
                Transport::builder_dangerous(&host)
            }
            _ => return Err("Invalid PWQ_SMTP_SECURITY for this relay"),
        };
        if !username.is_empty() {
            builder = builder.credentials(Credentials::new(username, password));
        }
        Ok(Some(Self {
            transport: builder.port(port).timeout(Some(DEADLINE)).build(),
            from,
            origin,
            slots: Semaphore::new(4),
        }))
    }

    pub(super) async fn send(&self, to: Address, code: &str) -> bool {
        self.deliver(to,"Power Word Quill invitation",format!(
            "You have been invited to Power Word Quill. Open this private link to review the invitation and decide whether to join.\n\n{}/#invite={code}\n\nPlease do not forward this link. If you were not expecting this invitation, you can ignore this email.",
            self.origin
        )).await
    }

    pub(super) async fn account(&self, to: Address, code: &str, reset: bool) -> bool {
        let (subject, step) = if reset {
            (
                "Reset your Power Word Quill password",
                "Choose Forgot password on the sign-in page and enter this password reset code.",
            )
        } else {
            (
                "Verify your Power Word Quill email",
                "Choose Contact email under Security and enter this verification code.",
            )
        };
        self.deliver(to,subject,format!(
            "Open {}/ in your browser. {step}\n\n{code}\n\nThis single-use code expires in 15 minutes. Never forward it. If you did not request it, ignore this message.",
            self.origin
        )).await
    }

    async fn deliver(&self, to: Address, subject: &str, body: String) -> bool {
        let Ok(_slot) = self.slots.try_acquire() else {
            return false;
        };
        let Ok(message) = Message::builder()
            .from(self.from.clone().into())
            .to(to.into())
            .subject(subject)
            .body(body)
        else {
            return false;
        };
        matches!(
            timeout(DEADLINE, self.transport.send(message)).await,
            Ok(Ok(_))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configure(values: &[(&str, &str)]) -> Result<Option<Mailer>, &'static str> {
        Mailer::from_settings(|name| {
            values.iter().find(|(key, _)| *key == name).map_or_else(
                || match name {
                    "PWQ_PUBLIC_ORIGIN" => "https://PWQ.example:443/".into(),
                    "PWQ_SMTP_HOST" => "smtp.example".into(),
                    "PWQ_SMTP_FROM" => "quill@example.org".into(),
                    _ => String::new(),
                },
                |(_, value)| (*value).to_owned(),
            )
        })
    }

    #[test]
    fn tls_and_origin_are_required_except_for_unauthenticated_local_tests() {
        assert!(matches!(configure(&[("PWQ_SMTP_HOST", "")]), Ok(None)));
        for security in ["", "starttls", "tls"] {
            let mail = configure(&[
                ("PWQ_SMTP_SECURITY", security),
                ("PWQ_SMTP_USERNAME", "sender"),
                ("PWQ_SMTP_PASSWORD", "test"),
            ])
            .expect("configured")
            .expect("enabled");
            assert_eq!(mail.origin, "https://pwq.example");
        }
        for invalid in [
            ("PWQ_SMTP_USERNAME", "sender"),
            ("PWQ_SMTP_PASSWORD", "test"),
            ("PWQ_SMTP_HOST", "smtp://example.org"),
            ("PWQ_SMTP_FROM", ""),
            ("PWQ_SMTP_PORT", "0"),
            ("PWQ_SMTP_SECURITY", "plaintext"),
            ("PWQ_SMTP_SECURITY", "loopback"),
            ("PWQ_PUBLIC_ORIGIN", "http://example.org"),
            ("PWQ_PUBLIC_ORIGIN", ""),
            ("PWQ_PUBLIC_ORIGIN", "https://user@example.org"),
        ] {
            assert!(configure(&[invalid]).is_err());
        }
        for host in ["127.0.0.1", "::1"] {
            let test = [("PWQ_SMTP_SECURITY", "loopback"), ("PWQ_SMTP_HOST", host)];
            assert!(configure(&test).is_ok());
            assert!(
                configure(&[
                    test[0],
                    test[1],
                    ("PWQ_SMTP_USERNAME", "sender"),
                    ("PWQ_SMTP_PASSWORD", "test"),
                ])
                .is_err()
            );
        }
    }

    #[test]
    fn only_one_bare_mailbox() {
        assert!(address("player+one@example.org").is_ok());
        for invalid in [
            "",
            "guest",
            "a@example.org,other@example.org",
            "Player <a@example.org>",
            "a@example.org\r\nBcc: test@example.org",
        ] {
            assert!(address(invalid).is_err());
        }
    }
}
