# Read a shared session

A PWQ Server workspace contains the sessions published to it. Your desktop can be offline once publication finishes. Local Sync still connects directly to your paired desktop.

## Android

1. In the Android prototype open the left drawer and choose **PWQ Server → Connect to server**.
2. Select the cloud destination or **Self-hosted**. Use the origin of a trusted HTTPS server. The phone requires a trusted public certificate and rejects redirects.
3. [Sign in](signin.md) using a username and password, a linked browser identity or a device token.
4. Choose one workspace, then a campaign and session. Open each session you want to keep available offline.

The phone reads transcripts, actors, highlights and reference titles. Long-pressing a highlight sets a colour on this phone only. Editing shared data, recording and audio playback are unavailable in this reader.

While the app is in the foreground it checks the catalogue when the server reports a change. If the proxy cannot forward WebSockets, the reader polls instead. It downloads the open transcript when its version changes. Each response is limited to 64 MiB.

The server token, catalogue, opened sessions and local colour choices are encrypted in private app storage with a key protected by Android Keystore. Switching to **Local Sync** retains these downloads and switching back retains the desktop pairing. To change workspaces or remove the local copy, use **PWQ Server → Sign out and clear downloads**. Sign-out also requests server revocation, which signs out desktops approved by this phone. If offline, revoke the device in the browser. A phone that is offline can still read saved sessions. A server access denial on refresh clears the local server account and downloads.

## Browser editor

Sign in to the server, open a session and choose **Open editor** in the same tab. The editor uses your tab's sign-in. The URL identifies a workspace, campaign and session. Sharing it does not grant access.

Edit the dialogue, speaker, actor or classification in a speech row and choose **Save**. This stages the correction in the tab. **Save to server** submits the staged changes against the version you opened. You need permission to edit that session. Foundry events are read-only.

**Save copy** downloads the current transcript as a local JSONL file. It does not update the server or the original desktop archive. If another reader changed the session, save a copy before reloading and reconcile your corrections against the new version. Returning to **Library** or reloading can discard unpublished edits.

The browser editor opens a snapshot of the transcript. It does not load recordings, private desktop sidecars or word confidence from this endpoint. The standalone JSONL editor and desktop **Open in Browser** shares remain independent of PWQ Server.

### Enable the editor on a self-hosted server

Build the browser bundle with `./scripts/build.sh web`. Make the complete `dist/web/` directory available to the server and set `PWQ_EDITOR_DIR` to its absolute path before starting the server. The editor must share the same HTTPS origin as the library. Keep the contents of this directory restricted to trusted application assets. Forward `/editor/`, `/api/v1/` and WebSocket upgrades for `/api/v1/events` to the server.
