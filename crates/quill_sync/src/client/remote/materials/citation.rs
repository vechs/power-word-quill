//! A citation is the reviewed reference to a server row. No phone text,
//! highlight notes, filenames or private source labels are sent.
use super::*;

/// Opaque citation pinned to a server account, campaign, session and revision.
#[derive(Clone, PartialEq, Eq)]
pub struct MaterialCitation {
    account: String,
    session: String,
    line: String,
    version: u64,
}

impl std::fmt::Debug for MaterialCitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaterialCitation").finish_non_exhaustive()
    }
}

impl ClientState {
    /// Review a linked row from the open, completed server transcript. Never
    /// infer a session from an actor, date, line of dialogue or local title.
    pub fn material_citation(&self, session: &str, line: &str) -> Option<MaterialCitation> {
        let (version, _) = self.citable_line(session, line)?;
        Some(MaterialCitation {
            account: self.account_id.clone(),
            session: session.into(),
            line: line.into(),
            version,
        })
    }

    fn citable_line(&self, session: &str, line: &str) -> Option<(u64, &Line)> {
        if self.completed_session()? != session
            || !self.shared.writable
            || !uuid(line)
            || self.access.as_ref().is_some_and(|a| !a.can_copy())
        {
            return None;
        }
        let source = self
            .catalog
            .as_ref()?
            .sessions
            .iter()
            .find(|s| s.id == session && s.campaign_id == self.shared.campaign && !s.live)?;
        let version = source.revision.parse().ok()?;
        if version == 0 {
            return None;
        }
        let mut matching = self.lines.iter().filter(|row| row.id == line);
        let first = matching.next()?;
        matching.next().is_none().then_some((version, first))
    }
}

impl MaterialCitation {
    /// Recheck identity, rights and revision before showing the current line.
    pub fn current<'a>(&self, state: &'a ClientState) -> Option<&'a Line> {
        let (version, row) = state.citable_line(&self.session, &self.line)?;
        (self.account == state.account_id && self.version == version).then_some(row)
    }

    /// The reviewed session version. This is independent of the publication version.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub(super) fn append(&self, body: &mut Value, campaign: &str) -> io::Result<()> {
        let (cid, sid) = self.session.split_once('/').ok_or_else(invalid)?;
        if cid != campaign || !uuid(sid) || !uuid(&self.line) || self.version == 0 {
            return Err(invalid());
        }
        body["session"] = json!(sid);
        body["line"] = json!(self.line);
        body["source_version"] = json!(self.version);
        Ok(())
    }
}
