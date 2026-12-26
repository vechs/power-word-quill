# What leaves your computer?

Tell everyone before a sound check or recording. Agree on whether the group wants to retain audio, use an external model or share an archive.

| Action | Data involved |
| --- | --- |
| [Sound Check](../guide/record.md#sound-check) | Only an explicit microphone test opens the input. Its three-second sample stays in memory for local playback and is discarded when the panel closes. Checking Foundry registration makes no relay request. |
| Capture, Whisper, speaker detection | The app processes speech and on-screen indicators locally. Captured frames are processed in memory. Recordings and campaign history remain on disk. |
| [Import recording](../guide/library.md#import-an-existing-recording) | FFprobe and FFmpeg inspect and decode the files locally. Selected audio and the resulting transcript follow normal campaign sharing settings. Skipped tracks and video stay out of the session. |
| Ignore a Discord name | Matching speech can be excluded from attribution and text. Anyone audible on the Discord track can still be heard on playback and export. |
| [PWQ Server](../server/index.md) | Linking publishes selected sessions in each linked campaign (by default all sessions), including live speech, explicitly shared highlight notes and reference headings. Optional audio uploads can be [limited to individual sessions and tracks](../server/desktop.md#choose-recordings). They can include ignored voices. Server operators can read stored data. Only submit [worker jobs](../server/media.md) to trusted machines. |
| [Local Sync](../guide/local-sync.md) | Authorised phones can read all current and future campaigns, including live dialogue, explicitly shared highlight notes and reference titles. Network discovery announces the service locally. Revocation stops further updates. Use **Forget desktop** on the phone to erase saved copies. |
| [Campaign index](storage.md#campaign-index) | SQLite stores a local copy of transcript content, including binned text. Your file sync or backup service may copy it. |
| [Highlights](../guide/notebook.md#annotate-a-passage) | A regular mark shares its position, colour and any shared note with readers. **Highlight privately** keeps the entire mark off sync, Markdown, browser search and transcript tools. The dialogue remains visible. Full ZIP backups keep both kinds of marks. |
| Local review and chapters | These work offline. Rewhisper runs on the saved clip. |
| [Assistant](../assistant/overview.md) | Ask and model review share context with your chosen provider. Check the session scope, reference switch and tool limit first. A [local server](../assistant/local.md) controls its own logging and forwarding. |
| [MCP](../assistant/mcp.md) | A trusted external client with the bearer token can access campaign-wide data and may forward it. Stop the server to revoke access. |
| [Foundry](../foundry/events.md) | The player’s module forwards eligible events through your relay during a subscription. The desktop stores accepted events in the timeline. [Library access](../foundry/index.md#browse-the-world) is opt-in. The relay can read the documents it forwards. Private links store identifiers. A GM’s saved copy can outlive the original permissions. |
| [Curate](../guide/knowledge.md#prepare-a-review) | For either destination, **Use Assistant to Review** sends the selected session and disclosed context to your configured model before you approve any drafts. Knowledge entries stay private unless shared separately. |
| [Obsidian](../assistant/obsidian.md) | The vault is local to its campaign. A sync provider or plugin can copy vault content elsewhere. |
| [Shareable files](../guide/library.md) | Search filters do not limit transcript exports. HTML with audio includes complete referenced recordings, even when the corresponding transcript hides some lines. Review clips for other voices. |
| [Reviewed browser copy](../guide/library.md#share-one-session-in-a-browser) | A separate link serves only the approved text. Review the dialogue for secrets. **Local network** uses unencrypted HTTP. Stopping the server cannot recall a copy already viewed or saved. |
| [Hosted session](../guide/library.md#share-one-session-in-a-browser) | A private link opens a snapshot on this computer. The snapshot includes the source, local date and available confidence. Anyone with access can request matches for visible names in the campaign lists, the GM role, chapter and scene titles, active citation titles and headings, highlight colours and review status. Query text stays in the browser. Explicit local network sharing sends that snapshot and any requested full audio over unencrypted HTTP to devices with the link. Stop sharing to prevent further requests. PWQ may keep a single compact snapshot in memory for reuse until you switch sessions or campaigns. Previously loaded data stays in the recipient’s browser. |
| [Standalone browser editor](../development/browser.md) | Files are read on device. A saved copy contains the original public feed and appended corrections. Only serve the application directory, never the recordings or campaign folder. |
| [ZIP](../guide/library.md) | Review included audio, roster, references, notes and historical feed before sharing. A single-session archive can contain campaign-wide information. |

## Removing text is different from redacting a recording

Binning an entry or correcting its text preserves published JSONL history and the shared audio. Emptying a whole session from the Bin removes its feed and unneeded files locally. Existing copies, exports, vault files and external readers can retain data. For limited disclosure, [review a player or public copy](../guide/library.md#review-a-copy-before-sharing) and remove identifying details from the dialogue. ZIP archives retain history and can include recordings.

## Local speech processing

Power Word Quill draws on [Handy](https://github.com/cjpais/Handy/tree/cbde284ecdd9c157a9fea81ee7459b4967f9d840) and uses [Earshot](https://github.com/pykeio/earshot/tree/6d3a4a0025cf94a20401bf55028755ad20b7b9a5) to detect speech on your device. Neither project receives your audio. Read their MIT notices in **Settings → About** or on the [Acknowledgements page](acknowledgements.md).
