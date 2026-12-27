# Troubleshooting

## Capture never starts

1. Check **Settings → Audio**. Reconnect the selected microphone or choose a working input. On macOS check microphone access for Power Word Quill. Silence is valid, but the application needs actual buffers.
2. [Try microphone-only recording](guide/record.md). If it works, check the Discord source separately. On macOS 15.2 and later select a Discord window or application in the system picker. On Linux [test the portal](platforms/probes.md). On Windows restore the Discord window and check for blank frames.
3. If a device drops during a call, watch the status after reconnecting. A different default device may need a new selection. Check the health markers for gaps. Avoid opening two writers on one campaign.

## Everyone is labelled Discord speaker

Keep the voice roster and speaking indicators visible to the selected source. For a shared display, remove windows obscuring Discord. Match the exact display names in [Campaign settings](guide/campaigns.md), including guests. Check the [ignore list and unidentified audio setting](guide/record.md). Simultaneous talkers share one remote audio track.

## Playback or a name is missing

- In **All sessions**, choose a timestamp from a finished recording. Older text-only sessions have no playback. Check both mute controls and output selection.
- If the actor picker is empty, select the row’s session and import the character into **Current Actors**. Batch selections need actors common to all selected sessions.
- After a crash, keep the session folder intact and [check recovery](guide/playback.md). Check free disk space before retrying.

## A generated file conflicts with my edits

Back up any manual edits to a managed file. If the app reports a changed generated file, move the edited copy out of the managed location before publishing again. Put personal writing in [Player Notes](assistant/obsidian.md). Confirm the selected campaign still points to the right vault.

## PWQ Server requests keyring access

PWQ tries to resume a saved login silently on macOS and Linux. If sync is paused because the keyring is locked, open **Settings → Connected Devices → Recheck**. If the server ends the session, choose **Sign in** and use your usual sign-in method. See [Returning to a saved login](server/desktop.md#returning-to-a-saved-login).

If prompts return after local Mac rebuilds, [use a consistent signing identity](development/signing.md). Keep keyring protection enabled. See [Returning to a saved login](server/desktop.md#returning-to-a-saved-login) for app-specific access and revocation steps.

## An integration is offline

- **Assistant** — unlock the system credential store or check the [local inference port and model ID](assistant/local.md).
- **MCP** — check the listener, current campaign, endpoint and fresh token in [Assistant settings](assistant/mcp.md).
- **Foundry** — inspect the GM, player and recorder [connection states](foundry/operations.md) in that order.

When reporting a problem, include the app version, OS, architecture and steps with synthetic data. Remove names, absolute paths, secrets, recordings and dialogue from any logs or screenshots.
