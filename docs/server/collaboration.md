# Collaborate on a campaign

## Invite someone

In the server's browser interface choose a workspace, then **Settings → Invite member**. Pick a role and scope. Publish a campaign before inviting people if they should only see that campaign. **All current and future campaigns** also grants access to campaigns added later. A single-use code expires after 24 hours. Send it privately.

A new member fills in their username, password and invitation code on the sign-in page and chooses **Create account**. Existing users sign in and choose **Settings → Join workspace**. Each account can have one role and scope per workspace. The owner can remove a member and issue a fresh invitation to change either.

| Action within scope | Viewer | Player | Editor | GM | Owner |
| --- | --- | --- | --- | --- | --- |
| Read transcripts, shared highlights and visible materials, play uploaded audio | Yes | Yes | Yes | Yes | Yes |
| Write notes and source-linked knowledge | — | Yes | Yes | Yes | Yes |
| Edit speech and shared highlights, create handouts, mark a claim confirmed, request jobs | — | — | Yes | Yes | Yes |
| Use the GMs audience | — | — | — | Yes | — |
| Publish or withdraw desktop sessions, invite members and register workers | — | — | — | — | Yes |

The GM role is separate from the speaker marked GM in Campaign Settings. The owner can invite a GM. To include an owner in a private discussion, use **Selected members**. Use a separate workspace if a participant needs a different role for another campaign.

## Private notes and shared evidence

Open a session and select **Materials**. Search across titles, text, type, visibility and status for the entire campaign. Choose **New material** or use **Add note** beside a transcript entry to preselect its source.

- **Note** records a reminder or observation. **Only me** is the default, including for players in a workspace owned by someone else.
- **Handout** distributes text to the chosen audience. Use **Selected members** to share a clue with a single player or **Campaign members** for the whole party. File attachments are outside this preview.
- **Knowledge** requires a source line. The server records the session, revision, entry ID and timestamp. If the source changes while you are writing, reload and check the new version before saving. Use **Source** to return to that line. The link can become unavailable if the line or session is removed.

Mark a claim as unverified, a theory, a character statement or a contradiction. Authors with editing permission can explicitly mark their own claims confirmed. For example, record a sailor's claim about a missing ferry as a statement. A player can write a theory about it without changing the original. The server makes no automatic judgements about truth. These materials live on the server independently of Obsidian.

Only the author can edit or remove their material. Changing the audience changes who can read it next. The original transcript is still visible to everyone with access to that campaign. Use private materials for secrets and keep secrets out of session text, highlights and audio.

## Edit together

In **Transcript**, **Edit** changes one speech row. Foundry events are read-only. **Highlight** creates a shared highlight for the whole entry. Use **Edit highlight** to adjust the text and swatch or remove it. Anyone with session access can see these highlights. Use **Add note** for a private comment.

Edits require the revision you opened. If someone else saved first, copy your draft before reloading and compare changes. On the publishing computer, [review server edits](desktop.md#review-changes) before applying them to local history. The browser library saves directly to the server. The optional GPUI editor stages changes until **Save to server**.

## Revoke access

A workspace owner can **Remove** a member or **Expire all invitations** in Settings. Rejoining requires a new invitation. Check selected audiences again before sharing more. Revoke a lost device separately under **Devices**. A device token carries its account's library permissions across workspaces. Keep each token private and create a fresh one for each client.
