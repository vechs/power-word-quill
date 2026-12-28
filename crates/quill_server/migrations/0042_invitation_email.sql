-- Bound the rolling-window check to recent invitation delivery reservations.
CREATE INDEX invitation_mail_window ON workspace_audit(at) INCLUDE (actor)
    WHERE action='Requested invitation email';
