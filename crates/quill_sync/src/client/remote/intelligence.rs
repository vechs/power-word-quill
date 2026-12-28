//! A phone request cannot switch credentials, sessions or versions in flight.
use super::*;
use crate::intelligence::{Command, History};

pub(crate) struct Request {
    account: String,
    session: String,
    version: u64,
    command: Command,
    reply: mpsc::Sender<History>,
}

impl ClientState {
    /// The completed, editable version currently authorised for inference.
    pub fn intelligence_version(&self) -> Option<u64> {
        self.completed_session()?;
        self.edits.as_ref().map(|edits| edits.version())
    }
}
impl Client {
    /// Submit a request asynchronously. A dropped channel means the caller
    /// should refresh the selected session before making any further decisions.
    pub fn intelligence(
        &self,
        account: String,
        session: String,
        version: u64,
        command: Command,
    ) -> mpsc::Receiver<History> {
        let (reply, rx) = mpsc::channel();
        let _ = self.actions.send(Action::Intelligence(Box::new(Request {
            account,
            session,
            version,
            command,
            reply,
        })));
        rx
    }
}
impl Remote {
    pub(super) fn intelligence(&mut self, request: &Request) {
        let Some(account) = &self.account else { return };
        let state = &self.reader.ui;
        if !self.reader.network.active
            || state.account_id != request.account
            || account.scope() != request.account
            || state.completed_session() != Some(request.session.as_str())
            || state.intelligence_version() != Some(request.version)
        {
            return;
        }
        let Some((cid, sid)) = request.session.split_once('/') else {
            return;
        };
        let (Ok(workspace), Ok(campaign), Ok(session)) =
            (account.workspace.id.parse(), cid.parse(), sid.parse())
        else {
            return;
        };
        if let Ok(history) = request.command.execute(
            &self.http,
            &account.origin,
            &account.token,
            workspace,
            campaign,
            session,
        ) && history.version == request.version
        {
            let _ = request.reply.send(history);
        }
        self.refresh = Instant::now();
    }
}
