# Workspace operations

Self-hosted and managed deployments use the same server executable and commands. Run them from a trusted operator environment with `PWQ_DATABASE_URL` pointing at the PostgreSQL writer. They do not require access to media, open a public port or send email. Run [schema checks and migrations](deploy.md#check-and-apply-schema-updates-separately) first.

## Provision a separate workspace

Use this for a new owner with an independent workspace on the same server. For an existing account, use [invitations and membership controls](collaboration.md). Normal installations can still use [first-run setup](deploy.md).

1. Generate a fresh workspace UUID. Use a password manager to generate a unique random owner password. Store the request outside the checkout in a private temporary file readable only by the operator (mode `0600`) or use a secret manager to pipe it directly.
2. Provide all five fields below. Replace the example ID, name and username. The placeholder password is deliberately too short.
3. Check the writer host and database name. Replace `pwq` with the database name to confirm. Never pass the request in a command argument.
4. Verify the workspace ID and `created` flag. Deliver the password privately, have the owner [change it](signin.md) and securely discard the temporary request. The password remains usable until changed.

```json
{
  "workspace_id": "5d0fe9e0-64a6-458f-bd80-8a19a5d09f42",
  "name": "Example guild",
  "owner": "guild-owner",
  "password": "REPLACE",
  "recording_limit": 10737418240
}
```

```sh
quill_server --provision-workspace --confirm-database pwq < /secure/request.json
```

The request accepts at most 8 KiB. Passwords must be 12 to 512 UTF-8 bytes without line breaks or NUL. The operator recording limit is measured in bytes per workspace. Use `null` for unlimited storage or `0` to block new reservations. A lower owner limit still applies. Other workspaces, including those created later by the same person, have independent limits.

A single transaction creates the workspace, owner, limit and audit event. Replaying the same request after a lost response returns `created: false` while the original workspace, ownership, owner credentials and operator limit still match. A conflicting retry fails without attaching an existing account or resetting a password. On a newly migrated empty database, creating this first owner before starting the web process also satisfies initial account setup.
