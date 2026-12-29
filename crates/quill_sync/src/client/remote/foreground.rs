//! A short-lived server reader. No cache, edits, pairing, or local filesystem.
use super::*;

/// A device credential bound to exactly one HTTPS origin for foreground reads.
/// Drop the client on backgrounding or sign-out. No credential enters a view.
pub struct ForegroundReader {
    http: ureq::Agent,
    origin: String,
    token: Mutex<Option<String>>,
}

impl ForegroundReader {
    /// Validate the origin and credential before the first request.
    ///
    /// # Errors
    /// Returns an error for insecure origins or malformed tokens.
    pub fn new(address: &str, token: String) -> io::Result<Self> {
        let origin = origin(address)?;
        if token.len() > 4096 {
            return Err(invalid());
        }
        crate::signin::device_authorization(&token)?;
        Ok(Self {
            http: agent(),
            origin,
            token: Mutex::new(Some(token)),
        })
    }

    /// Forget the credential and stop any in-flight operation from issuing further requests.
    pub fn close(&self) {
        if let Ok(mut token) = self.token.lock() {
            *token = None;
        }
    }

    fn read<T: serde::de::DeserializeOwned>(&self, path: &str) -> io::Result<T> {
        let token = self
            .token
            .lock()
            .ok()
            .and_then(|stored| stored.clone())
            .ok_or(io::ErrorKind::PermissionDenied)?;
        fetch(&self.http, &self.origin, &token, path)
    }

    /// Fetch the current list of authorised workspaces.
    ///
    /// # Errors
    /// Fails on network, permission or malformed response errors.
    pub fn workspaces(&self) -> io::Result<Vec<Workspace>> {
        let list: Vec<Workspace> = self.read("workspaces")?;
        let mut seen = std::collections::HashSet::new();
        if list
            .iter()
            .any(|w| !uuid(&w.id) || !uuid(&w.user_id) || !seen.insert(&w.id))
        {
            return Err(invalid());
        }
        Ok(list)
    }

    /// Read only sessions the selected workspace currently permits.
    ///
    /// # Errors
    /// Fails on revocation, account mismatch or malformed catalogue data.
    pub fn sessions(&self, selected: &Workspace) -> io::Result<Vec<Session>> {
        if !self
            .workspaces()?
            .iter()
            .any(|w| w.id == selected.id && w.user_id == selected.user_id)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let snapshot: edits::ServerCatalog =
            self.read(&format!("workspaces/{}/catalog", selected.id))?;
        let catalog = snapshot.into_catalog();
        let mut seen = std::collections::HashSet::new();
        if catalog.id != selected.id
            || catalog
                .sessions
                .iter()
                .any(|s| identity(s).is_none() || !seen.insert(&s.id))
        {
            return Err(invalid());
        }
        Ok(catalog.sessions)
    }

    /// Recheck grants and load the latest authorised version of one transcript.
    ///
    /// # Errors
    /// Fails on missing access, stale revisions, identity or transport errors.
    pub fn transcript(
        &self,
        workspace: &Workspace,
        session: &Session,
    ) -> io::Result<(Session, Vec<Line>)> {
        let fresh = self
            .sessions(workspace)?
            .into_iter()
            .find(|s| s.id == session.id && s.campaign_id == session.campaign_id)
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let path = format!("workspaces/{}/sessions/{}", workspace.id, fresh.id);
        let data: Transcript = self.read(&path)?;
        let rows = validated_rows(&fresh, data)?;
        Ok((fresh, rows))
    }
}

fn identity(session: &Session) -> Option<(&str, &str)> {
    let (campaign, id) = session.id.split_once('/')?;
    (uuid(campaign) && uuid(id) && session.campaign_id == campaign).then_some((campaign, id))
}

fn validated_rows(session: &Session, data: Transcript) -> io::Result<Vec<Line>> {
    let (campaign, id) = identity(session).ok_or_else(invalid)?;
    if data.campaign_id != campaign || data.id != id || data.version.to_string() != session.revision
    {
        return Err(invalid());
    }
    Ok(data.lines.into_iter().map(|row| row.line).collect())
}

impl std::fmt::Debug for ForegroundReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ForegroundReader").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn foreground_checks_origins_and_exact_session_revisions() {
        for bad in [
            "http://localhost",
            "https://user@example.test",
            "https://example.test/?q=a",
        ] {
            assert!(ForegroundReader::new(bad, "fixture".into()).is_err());
        }
        assert!(ForegroundReader::new("https://example.test/pwq", "a b".into()).is_err());
        let cid = Uuid::new_v4().to_string();
        let sid = Uuid::new_v4().to_string();
        let mut session = Session {
            campaign_id: cid.clone(),
            id: format!("{cid}/{sid}"),
            revision: "4".into(),
            ..Session::default()
        };
        let data = |version| {
            serde_json::from_value(json!({"campaign_id":cid,"id":sid,"version":version,"lines":[]}))
                .expect("fixture")
        };
        assert!(validated_rows(&session, data(4)).is_ok());
        assert!(validated_rows(&session, data(3)).is_err());
        session.id = format!("{cid}/../{sid}");
        assert!(identity(&session).is_none());
        session.id = format!("{cid}/{}", Uuid::new_v4());
        assert!(validated_rows(&session, data(4)).is_err());
    }
}

#[cfg(test)]
mod tls_tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn foreground_refresh_rechecks_membership_before_each_read() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let mut remote = Remote::restore(temp.path(), &[5; 32])?;
        let (base, listener, config) = super::super::tests::test_https(&mut remote);
        let mut reader = ForegroundReader::new(&base, "fixture-token".into())?;
        reader.http = remote.http.clone();
        let wid = Uuid::new_v4();
        let cid = Uuid::new_v4();
        let sid = Uuid::new_v4();
        let grants = json!([{"id":wid,"name":"Port","role":"player","user_id":Uuid::new_v4()}]);
        let catalog = json!({"id":wid,"name":"Port","references":[],"sessions":[{
            "campaign_id":cid,"campaign":"Coast","id":format!("{cid}/{sid}"),"name":"Ferry","revision":"9","live":false
        }]});
        let transcript = json!({"campaign_id":cid,"id":sid,"version":9,"lines":[{
            "id":"line","time":"12:00","speaker":"Guide","text":"A new pier.","tag":"ic","notes":[]
        }]});
        let fixture = thread::spawn(move || -> io::Result<()> {
            let config = Arc::new(config);
            for (path, payload) in [
                ("workspaces".into(), grants.clone()),
                ("workspaces".into(), grants.clone()),
                (format!("workspaces/{wid}/catalog"), catalog.clone()),
                ("workspaces".into(), grants),
                (format!("workspaces/{wid}/catalog"), catalog),
                (format!("workspaces/{wid}/sessions/{cid}/{sid}"), transcript),
                ("workspaces".into(), json!([])),
            ] {
                let (tcp, _) = listener.accept()?;
                configure(&tcp)?;
                let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("fixture TLS");
                let mut stream = StreamOwned::new(tls, tcp);
                let mut req = BufReader::new(&mut stream);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(req.read_line(&mut head)? > 0);
                }
                assert!(head.starts_with(&format!("GET /api/v1/{path} ")));
                assert!(
                    head.to_lowercase()
                        .contains("authorization: bearer fixture-token\r\n")
                );
                let body = payload.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )?;
            }
            Ok(())
        });
        let workspace = reader.workspaces()?.remove(0);
        let session = reader.sessions(&workspace)?.remove(0);
        let (_, rows) = reader.transcript(&workspace, &session)?;
        assert_eq!(rows[0].text, "A new pier.");
        assert_eq!(
            reader
                .transcript(&workspace, &session)
                .expect_err("revoked")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        fixture.join().expect("local fixture")?;
        reader.close();
        assert_eq!(
            reader.workspaces().expect_err("closed").kind(),
            io::ErrorKind::PermissionDenied
        );
        Ok(())
    }
}
