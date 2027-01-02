# Archive and settings layout

## Desktop settings

Use **Settings** for changes and quit before making an offline backup. The legacy directory name keeps earlier preferences readable. These files are separate from the campaign root.

| System | Default settings location |
| --- | --- |
| macOS | `~/Library/Application Support/call-notes/settings.json` |
| Linux | `$XDG_CONFIG_HOME/call-notes/settings.json` or `~/.config/call-notes/settings.json` |
| Windows | `%APPDATA%\call-notes\settings.json` |

The settings file holds presentation preferences, paths, device choices, the selected provider and model, sharing options, per-provider ports, MCP preferences, shortcut overrides and ignore rules. Cloud keys use the operating system’s credential store. A campaign’s device-local vault mapping is keyed by UUID. For isolated tests set `CALL_NOTES_PREVIEW_HOME` to a fresh directory before opening the executable. It supplies a separate settings file and Transcripts folder. Avoid entering real credentials during tests.

[Local Sync](../guide/local-sync.md) stores the computer’s private TLS key and approved device certificates in `connected-devices/trust.json` next to the settings file. Protect this directory like a credential. Keep it out of campaign transfers and shared folders. The Android reader keeps its own encrypted cache in app-private storage with a key protected by Android Keystore.

[PWQ Server](../server/desktop.md) stores shared sessions and materials in PostgreSQL, with optional recordings on disk or in object storage. The desktop stores the device token in the system keyring. Disconnecting leaves shared copies intact. [Back up the server](../server/deploy.md#back-up-and-upgrade) separately from the desktop.

## Campaign root

The default root is the platform Documents directory followed by `Transcripts`. Change it in **Settings → General**. Allow relocation to finish before opening another copy. This is a representative tree. Files appear as features are used.

```text
<Transcript_Path>/
  .call-notes-campaigns.json
  <Campaign_Name>/
    <session-UUID>.jsonl                 public live feed
    .callnotes/
      .foundry.json                      device-local relay URL, token and event exclusions
      .foundry-links.json                per-registration document IDs and published revisions
      Notebook.json                      private notes, handouts, claims and drafts
      room-layout.json                  device-local table and seat calibration
      campaign.sqlite3                   rebuildable local index
      actors.json
      Cast.json                          named groups and casts keyed by session UUID
      References.json
      ReviewedEntries.json
      obsidian-exports.json             generated file paths and content hashes
      <session-UUID>.session/            journal, recording, metadata, highlights, binned IDs
      Bin/                               recoverable session packages
      SharedAudio/<UUID>.session/        audio retained for surviving text-only merges
```

## Campaign index

Opening a campaign builds a local SQLite index in `.callnotes/campaign.sqlite3`. It contains transcript text, word timings, search data and session metadata, including highlights and Bin membership. Audio stays in the session packages. Large campaigns may take a few seconds to index the first time. Allow extra disk space for the index and temporary SQLite files. The [synthetic benchmark](../development/testing.md#compare-archive-reads) used about as much space for the index as for the private journals.

Power Word Quill checks for changed files when opening an index. It verifies the previous journal prefix before applying an append. A rewrite, split or merge can require replaying that session. The original private journals, legacy transcripts and JSON metadata remain the source of truth. The app can read them directly if the index is unavailable. Other programs can continue following the public JSONL feed.

For large campaigns the desktop can show a read-only preview while it prepares a directory of row IDs, turn boundaries and playback positions. Scrolling loads transcript text in pages of 512 rows and prefetches neighbouring pages. The timeline and Review Queue share up to five cached pages. Live lines are kept separately. Opening the Bin loads deleted entries on demand.

The directory grows with the number of entries. Bulk operations such as exports and direct archive recovery can temporarily use more memory. The first open of an older index adds navigation indexes in place. No session files need conversion.

To force a rebuild, quit all copies of Power Word Quill, move only `.callnotes/campaign.sqlite3` out of the campaign and reopen it. Leave the session packages, JSON files and public feeds in place. The app can also move a corrupt database aside as `campaign-<UUID>.invalid`. Treat both files as private. They can contain earlier versions of text. Exclude them from synchronisation and backups if you want to avoid copying redundant transcript data. Session ZIPs omit them automatically.

## Session packages

The private archive replays session data and corrections by line UUID. The [JSONL feed](feed.md) is a separate publication stream. Combining them as two transcript sources produces duplicate entries. Archive dates are seconds since 2001-01-01 UTC. Highlight ranges use UTF-16 code units. Display times use the local time zone.

| File | Purpose |
| --- | --- |
| `feed-journal.jsonl` | Pending and published records for append recovery |
| `recording.speaker-<uuid>.wav`, `recording.speakers.json` | Optional private per-stream audio and UUID-to-speaker mapping. Only the combined remote track and microphone are shared as source tracks in ZIPs. |
| `recording.microphone.wav`, `recording.discord.wav` | Synchronized mono 16 kHz audio, using RF64 beyond ordinary WAV limits |
| `recording.solo` | Marks a microphone-only recording |
| `waveform.png` | Rebuildable overview of the recording, stored with the source audio and excluded from ZIP exports |
| `recording.spatial` | Local array delays, seat names and retained multichannel overlap data, excluded from ZIP |
| `capture-health.jsonl` | Local capture warnings with offsets into the recording |
| `withdrawn-feed.jsonl` | Session feed preserved in the Bin until restore or permanent removal |
| `removed-entries.json` | Permanently removed row IDs applied after journal replay |

## Backup or move a game

For a full backup, finish recording, let the audio finalize, quit the app and copy the complete transcript root including hidden folders. Protect that copy like a credential because it can contain a Foundry token. Back up the vault separately. To give another person a copy, review [ZIP contents and exclusions](../guide/library.md) first.

For interrupted sessions, [let the app recover segments](../guide/playback.md) before moving files. Older sessions can lack duration, a public feed or audio. The app retains their dialogue.

## Scheduled incremental backups

Use [the desktop backup script](https://github.com/vechs/power-word-quill/blob/main/scripts/backup-library.py) with Python 3.10+ and [Restic](https://restic.readthedocs.io/en/stable/040_backup.html) on a trusted machine. It saves the whole transcript root, including the Bin, retained audio used by merged sessions, old journals, references, private drafts and pending jobs. It omits the Foundry registration file, the active SQLite index and session waveform previews. Register Foundry again after recovery. Keep separate backups for external vaults, linked files, desktop settings and [PWQ Server](../server/deploy.md#back-up-and-upgrade).

Use a dedicated transcript directory. Everything else in it can be copied too, including private paths and historical files. Keep the encrypted repository on a separate disk. Store a strong, unique password in a private file outside both directories. Keep an independent copy of the password somewhere safe. On macOS and Linux the file must belong to the backup account with owner-only access, for example mode 600. On Windows restrict the file to that account. Without this password you cannot recover the contents.

### Initialise once

These shell examples use placeholder paths. Set them to existing directories and a private password file. Start with a new, empty repository location.

```sh
repo="/Volumes/Backup/PWQ"
key="$HOME/.config/pwq/restic-password"
library="$HOME/Documents/Transcripts"
restic --repo "$repo" --password-file "$key" init
```

### Take a snapshot

Finish recording, wait for any queued changes and quit PWQ. Run the commands from your checkout. The helper keeps Restic credentials out of arguments and does not send data to PWQ Server.

```sh
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" backup "$library"
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" list
```

[Restic reuses unchanged data](https://restic.readthedocs.io/en/stable/040_backup.html). Each completed snapshot can be restored independently. The script checks file identities, sizes and timestamps before and after each backup. If the tree changes, the command fails and leaves any new snapshot unverified. This check cannot replace a quiescent source. Links and special files are rejected. Use a fresh repository after relocating the transcript root.

Schedule the backup command for a time when PWQ is closed. Use Task Scheduler on Windows, a user LaunchAgent on macOS, or a user timer or cron on Linux. Use absolute paths to Python and the script and make Restic available on the scheduler’s PATH. For example, this crontab entry runs at 03:15 daily.

```text
15 3 * * * /usr/bin/python3 /opt/pwq/scripts/backup-library.py --repository /mnt/backup/pwq --password-file /home/player/.config/pwq/restic-password backup /home/player/Documents/Transcripts
```

Monitor failures. PWQ does not install a scheduler, quit a running application or remove your local files.

### Verify and restore

```sh
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" check
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" restore "$HOME/PWQ-restore-test"
```

The check reads all repository data. A [verified restore](https://restic.readthedocs.io/en/stable/050_restore.html) needs a new directory outside the original root. By default it uses the newest completed snapshot. Add `--snapshot` followed by a full ID from `list` to choose another. Leave the original library intact. If verification fails, treat the destination as incomplete and retry into a different directory. Before adopting a restore, check the campaign catalogue, several older entries, highlights, playback around a merge and shared audio.

### Rehearse a complete desktop recovery

For a repeatable drill, keep PWQ closed from before taking a fresh snapshot until the comparison completes. Restore that snapshot into a new directory as above. Before opening either copy, compare the original with the restored folder.

```sh
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" verify-restore "$library" "$HOME/PWQ-restore-test"
```

This reads each included file in both trees, including large recordings in 1 MiB chunks. It checks relative paths, empty directories and SHA-256 digests. The comparison applies the backup omissions only to the original. An unexpected restored registration file or cache fails the drill. Links, files shared between the two trees and changes during the scan can also cause failure. The command keeps its comparison in memory and prints aggregate counts without listing private names or hashes.

A nonzero exit means the two trees could not be verified as equal. Check that you chose the right snapshot. An older snapshot can correctly differ from today's library. Keep both copies intact, repeat with a fresh snapshot and unused destination, and postpone pruning. If the original is unavailable, use Restic verification and the manual playback checks above. Matching bytes alone cannot establish whether the original was complete or whether server grants still work.

### Retention

Preview the [retention policy](https://restic.readthedocs.io/en/stable/060_forget.html) after a successful restore test.

```sh
python3 scripts/backup-library.py --repository "$repo" --password-file "$key" retention
```

The policy keeps the last two snapshots plus seven daily, four weekly and twelve monthly snapshots per host and source path. Add `--apply` only when you want to remove the older snapshot references. Unverified snapshots stay separate. Reclaiming unused data requires a separate Restic prune operation. Keep another verified backup before pruning.
