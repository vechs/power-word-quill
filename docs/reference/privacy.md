# What leaves your computer?

Tell everyone before a sound check or recording. Agree on whether the group wants to retain audio, use an external model or share an archive.

| Action | Data involved |
| --- | --- |
| Capture, Whisper, speaker detection | The app processes speech and on-screen indicators locally. Captured frames are processed in memory. Recordings and campaign history remain on disk. |
| Ignore a Discord name | Matching speech can be excluded from attribution and text. Anyone audible on the Discord track can still be heard on playback and export. |
| [Campaign index](storage.md#campaign-index) | SQLite stores a local copy of transcript content, including binned text. Your file sync or backup service may copy it. |
| Local review and chapters | These work offline. Rewhisper runs on the saved clip. |
| [Assistant](../assistant/overview.md) | Ask and model review share context with your chosen provider. Check the session scope, reference switch and tool limit first. A [local server](../assistant/local.md) controls its own logging and forwarding. |
| [MCP](../assistant/mcp.md) | A trusted external client with the bearer token can access campaign-wide data and may forward it. Stop the server to revoke access. |
| [Foundry](../foundry/events.md) | The player’s module forwards eligible events through your relay during a subscription. The desktop stores accepted events in the timeline. |
| [Obsidian](../assistant/obsidian.md) | The vault is local to its campaign. **Use Assistant to Review** sends the selected transcript and context to the configured model before you approve any files. A sync provider or plugin can copy vault content elsewhere. |
| [ZIP](../guide/library.md) | Review included audio, roster, references, notes and historical feed before sharing. A single-session archive can contain campaign-wide information. |

## Removing text is different from redacting a recording

Binning an entry or correcting its text preserves published JSONL history and the shared audio. Emptying a whole session from the Bin removes its feed and unneeded files locally. Existing copies, exports, vault files and external readers can retain data. For a limited disclosure, review a Markdown export and share only the passages you intend to share.

## Local speech processing

Power Word Quill draws on [Handy](https://github.com/cjpais/Handy/tree/cbde284ecdd9c157a9fea81ee7459b4967f9d840) and uses [Earshot](https://github.com/pykeio/earshot/tree/6d3a4a0025cf94a20401bf55028755ad20b7b9a5) to detect speech on your device. Neither project receives your audio. Read their MIT notices in **Settings → About** or on the [Acknowledgements page](acknowledgements.md).
