# PWQ Server

PWQ Server is an optional self-hosted campaign library in early preview. Publish a campaign once and the group can read sessions while the recording computer is offline. The server comes with its own browser interface. Players can keep private notes, discuss a claim with the party or follow a handout back to the conversation that inspired it.

See the [server roadmap](../development/server-roadmap.md) for proposed work and the differences between the signed-in library, the demo and the desktop app.

## Choose how to share

| Goal | Use |
| --- | --- |
| Read your entire desktop library on your own phone | [Local Sync](../guide/local-sync.md) with QR pairing and desktop approval |
| Show one snapshot while the app is open | [Open in Browser](../guide/library.md#share-one-session-in-a-browser) |
| Give players independent accounts and ongoing access to a campaign | PWQ Server |

## Try it with a test campaign

1. [Download the Compose files](deploy.md#compose-reference) and start PWQ Server with PostgreSQL. Open its HTTPS address and sign in with the bootstrap account.
2. [Sign in on the recording computer](signin.md). Choose **Self-hosted** for your own installation.
3. [Link the desktop](desktop.md). Start with a synthetic campaign and leave recording uploads off. The link includes earlier and future sessions.
4. In the browser, select the published session. Check the speaker, dialogue and timestamps. Try **Edit**, then open the desktop review to check what will be written to the archive.
5. [Invite a player](collaboration.md) with access to just this campaign. Send them a handout and verify the audience in a second account.
6. [Connect Android or use the browser editor](readers.md). Enable [recording uploads](media.md) only when the group agrees.

## What runs where

**You can run the library without a GPU or a worker.** The desktop still captures, transcribes and stores the original archive. The server handles publication, collaboration and playback of uploaded recordings. Add a [worker](media.md#when-do-i-need-a-worker) only to run speech or language model jobs submitted to the server.

The Rust server uses PostgreSQL for the published library, revisions, membership, materials and jobs. It can run alone or with [multiple server replicas](deploy.md#run-multiple-server-replicas) using a shared database and media store. Each client signs in to one HTTPS origin. The same API and permissions apply to every installation. No external PWQ account, subscription, vault or hosting service is required.

The server operator can read published content. Visibility rules apply within the application. There is no end-to-end encryption against the host. Use a trusted host, HTTPS and [private backups](privacy.md). Removing a session from the catalogue can leave revisions, uploaded recordings, materials and backups behind. Removing someone's access cannot erase copies they already saved.

Keep a separate backup of the desktop library. The shared data omits private desktop state and cannot replace a full archive. Review the [privacy guide](../reference/privacy.md) before sharing real data.
