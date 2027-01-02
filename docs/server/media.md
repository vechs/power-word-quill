# Recordings and inference workers

Recording uploads and remote inference are optional. A server session can contain text alone. Before enabling uploads, check consent for the entire recording, including any voices you chose to ignore in the transcript. By default members can play all tracks in visible sessions. A campaign owner can [restrict session and track access](api.md#session-permissions). Speech jobs require permission to copy and edit the transcript and hear the requested track. Changing access cancels affected pending jobs and revokes existing browser playback grants.

## Playback overview

When an overview is available, the hybrid Sessions player shows peaks for the entire selected track before playback. For new standard 44-byte-header mono or stereo 16-bit PCM WAV uploads, the server derives 1,024 peaks as chunks arrive. The optional `?overview=true` track list includes them only for tracks the listener may hear. A resumed upload continues from the same committed byte. The overview is removed with the upload. The player combines neighbouring peaks on smaller screens, keeping short sounds visible. On phones, starting playback of a long PCM WAV opens a 30-second waveform window. Swipe horizontally to browse without seeking, then tap the waveform to jump. The position slider still covers the whole recording. Playback follows the playhead until you pan. Seek or resume to follow it again.

The browser reads the visible portion in bounded ranges from the authorised upload, including older PCM WAVs without saved peaks. Unsupported tracks and unavailable ranges fall back to the overview or a live meter where the browser supports audio capture.

## Microphone rooms

For a distributed game, start with a shared session. In the hybrid portal find **Audio** in the **Sessions** toolbar, under **More session actions** on narrow screens. The campaign owner opens **Audio → Microphone room → Open room for 24 hours** and sends **Copy link** to participants. The link identifies the room. It contains no credential and grants no rights. Everyone must sign in with an existing browser account that can edit the session and access new recording tracks. A track allowlist excludes new tracks. Check session membership and the recording audience first. Editors can also edit the transcript.

1. Use the HTTPS link in a current desktop browser. Keep the tab active. Choose a public track label with up to 24 letters, digits, hyphens or underscores. Others see the label and status. Get permission from everyone in microphone range.
2. Confirm consent and click **Start microphone**. Grant the browser microphone request. Watch the recording indicator. Only your microphone is requested. The browser saves encrypted one-second blocks locally. Allow about 115 MB per hour plus overhead. Use headphones and keep the browser open.
3. Click **Stop microphone**. Check saved time, the offset from room opening and any gaps. **Discard take** abandons this attempt. **Upload saved audio** asks for confirmation before sharing the saved portion with everyone who can play this track. You can share one completed take per room.
4. If disconnected, return to the same room in the same browser profile and account before the room closes. A failed permission check or a prolonged loss of contact stops recording. The last unsaved portion may be lost. A saved draft can be uploaded without opening the microphone again. A retry continues from the confirmed upload offset. Partial uploads never appear in playback.
5. Reopen **Audio** to play a finished track. Wait for everyone to upload before choosing **Revoke room**. Revocation stops new requests and makes unfinished drafts unrecoverable. Existing shared tracks remain accessible under normal permissions.

Every participant gets an independent mono 16 kHz WAV. The browser estimates time from server round trips, pads late starts with silence, adjusts small rate differences and leaves gaps after long interruptions. This aligns tracks approximately to **room opening**, independently of any earlier desktop recording. Network jitter, device latency, tab suspension and sleep can degrade alignment. Check a shared audible cue before relying on timings. The room performs no automatic transcription. [Desktop recovery](desktop.md#recover-from-server) can import completed tracks as a separate audio session.

The draft key comes from the server. It is available to the same authorised account until upload, discard, expiry or revocation. The server can read uploaded audio. Clearing site data or losing the original browser profile loses pending drafts. The browser removes encrypted blocks after successful upload or discard and checks for stale local drafts when reopening the feature. Unfinished server uploads are subject to normal quota and cleanup rules. Expired room rows are removed when a new room opens.

## When do I need a worker?

Use the [base Compose file](deploy.md#compose-reference) for publishing and editing sessions, sharing notes and handouts, uploading recordings and playing them back. The desktop runs its own live transcription and local Rewhisper. None of these tasks requires a server worker or GPU.

The browser accepts a local start time and shows the earliest scheduled start in UTC on the queue card. When a job has waited two minutes past its eligible start, the browser checks recent worker capabilities against the submitted settings. A matching worker may be busy. Otherwise check that one worker supports the task, model, hardware and any requested speaker detection together. The panel never names workers or shows other users’ queues.

Use a worker for [campaign intelligence](intelligence.md), **Jobs** and equivalent API requests. Uploading audio does not start a job. Without a connected worker registered for that task, a job stays queued until a matching worker claims it, you cancel it or its inputs or permissions become invalid.

| Worker task | What it does | What to supply |
| --- | --- | --- |
| Whisper | Transcribes an uploaded track or range with whisper.cpp, converting with FFmpeg when necessary | `PWQ_WHISPER_MODEL` |
| Rewhisper | Transcribes an uploaded track or range again, optionally with a different model | `PWQ_REWHISPER_MODEL` or the Whisper model if omitted |
| Language model (`llm`) | Processes a campaign review step or a prompt submitted through Jobs | [Ollama or a Chat Completions endpoint](deploy.md#optional-inference-worker) |

The [worker image](deploy.md#optional-inference-worker) runs speech jobs on a CPU and includes FFmpeg and whisper.cpp. You supply the models. Each worker processes one job at a time. Allow temporary space for the original track and the WAV file. Long recordings and larger models can take time on a CPU. The worker limits each FFmpeg and whisper.cpp command to six hours and each language model request to 30 minutes. Results are suggestions for review and never update a transcript automatically.

## Bind a shared recording store

A replica can have a healthy database connection while pointing to an empty bucket. To keep that replica out of rotation, optionally bind the PostgreSQL database to its S3-compatible recording store.

1. Stop all servers, workers and maintenance jobs. Back up the database and bucket together. Confirm that the server environment points to the intended writer and bucket.
2. Run `quill_server --init-media-probe` once with the same environment. The command applies schema migrations, audits existing audio, writes and verifies one 16-byte marker under `pwq/probe/`, then records its opaque ID in PostgreSQL. It needs permission to list and read recordings and write and read the marker. Use a dedicated bucket. Running the command again verifies the existing marker and cannot replace it.
3. Start **all** replicas with the upgraded build and route traffic only to [ready replicas](deploy.md#health-probes-and-monitoring). Each replica needs read access to the marker. It starts unready, checks every 15 seconds after success and retries three seconds after a failed check. Each read has a five-second timeout. Health checks do not generate additional object requests.

While verification fails, the replica refuses new media uploads and recording reads. A separate verification before each deletion batch protects pending cleanup when a bucket is missing or wrong. Maintenance commands verify the marker too. This check detects mismatches after the polling interval. It cannot establish that every object exists, that a replicated bucket is current or that writes will succeed. Continue to monitor media failures.

Include the original marker in every bucket backup and migration. Restore it with the matching database. If verification fails, check the endpoint, credentials, region, bucket and marker before restarting traffic. Never issue a new marker to work around a failed restore. The binding stays in effect across restarts. Local filesystem deployments do not use it.

## Choose where to store audio

The server writes to `PWQ_MEDIA_DIR`, which defaults to `./data/media`. Mount this directory on persistent, private storage. Unix servers open each directory relative to the trusted storage root and reject symlinks. Other platforms use Apache OpenDAL’s filesystem backend with a temporary write directory on the same volume.

PWQ uses Apache OpenDAL for S3-compatible storage. Existing deployments can keep their directory or bucket, recording keys and bucket identity marker. Upgrading the server requires no data conversion. If you change storage locations, copy the contents and preserve the original marker before starting replicas.

For S3-compatible storage, set these environment variables on the server.

| Variable | Purpose |
| --- | --- |
| `PWQ_S3_BUCKET` | Existing private bucket dedicated to PWQ |
| `AWS_REGION` | Region accepted by your provider. Falls back to `AWS_DEFAULT_REGION`, then `us-east-1`. |
| `AWS_ENDPOINT` | Optional HTTPS endpoint for an S3-compatible service. Use the final endpoint directly. PWQ does not follow redirects. |
| `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY` | Supply both credentials together or omit both to use the AWS credential provider chain, including instance roles. |
| `AWS_SESSION_TOKEN` | Session token when using temporary access keys |
| `AWS_VIRTUAL_HOSTED_STYLE_REQUEST` | Set to `true` if the service requires the bucket in the hostname. Path-style requests are the default. |

If several endpoint variables are set, precedence is `AWS_ENDPOINT_URL_S3`, `AWS_ENDPOINT_URL`, `AWS_ENDPOINT`, then `AWS_S3_ENDPOINT`. Use `AWS_ALLOW_HTTP=true` only for isolated development services. Keep HTTPS enabled for deployments.

With the [Compose reference](deploy.md#compose-reference), put those variables in a private `s3.env` beside `compose.yaml`. Compose only injects variables listed in the service definition or its environment files. Create `s3.yaml` alongside it and run `docker compose -f compose.yaml -f s3.yaml up -d`. Keep using both files for subsequent operations.

```yaml
services:
  server:
    env_file:
      - ./s3.env
```

For example, a host with an instance role can use the following `s3.env` after substituting its own bucket and region. Omit `PWQ_S3_BUCKET` entirely for local storage. An empty bucket name or an incomplete access key pair stops startup so the server cannot silently write to the wrong store.

```dotenv
PWQ_S3_BUCKET=example-private-pwq-audio
AWS_REGION=us-east-1
```

Allow object reads and writes under `audio/`. The audit command also needs permission to list that prefix. Restrict object deletion to `audio/` for server replicas completing approved campaign deletions and for explicit cleanup. Bound stores also require read access under `pwq/probe/`. Keep the bucket private. All playback requests go through the server’s session permission check. The server operator and storage administrator can access the recordings. Enable encryption at rest in the storage layer.

Back up both PostgreSQL and the media directory or bucket. The database contains the ordered chunk manifest. Switching storage settings does not copy existing objects. Copy the complete `audio/` tree while the server is stopped before switching backends. A bound database requires S3 and its matching `pwq/probe/` marker, including after a migration. Incomplete uploads, replaced tracks and deleted sessions may retain stored objects. Collection is manual. Keep the storage root dedicated to one PWQ database. On Linux and macOS the server opens chunk directories relative to the configured root and refuses symbolic links below it. Use a private volume with file locking, atomic rename and directory sync support.

### Cloudflare R2

Use a private Standard bucket, a bucket-scoped S3 access key pair and the exact S3 endpoint shown in the R2 dashboard. An example configuration for a default location follows. Supply the credentials separately through the deployment's secret store.

```dotenv
PWQ_S3_BUCKET=example-private-pwq-audio
AWS_REGION=auto
AWS_ENDPOINT_URL_S3=https://ACCOUNT_ID.r2.cloudflarestorage.com
```

Leave path-style addressing enabled. Omit `AWS_REQUEST_PAYER` and the S3-managed encryption and KMS overrides. R2 supports the S3 object operations used for PWQ recording reads, writes, inventories and deletes. Check [Cloudflare's compatibility table](https://developers.cloudflare.com/r2/api/s3/api/) before adding provider-specific headers. The local fixture tests request shape against a loopback endpoint. Verify deployment credentials, identity binding and restore behaviour with disposable data before using a real library.

R2 lacks [S3 bucket versioning](https://developers.cloudflare.com/r2/api/s3/api/). Pair each recording backup with a database restore point. The age of the last **verified pair** determines how much recording history you could lose, even if the database archives changes every minute.

### Recover an unversioned bucket

1. Stop all PWQ writers, workers and automated cleanup. Keep PostgreSQL running. While writes are blocked, copy both `audio/` and `pwq/probe/` into a unique protected backup location. Keep an independent inventory of every key, length and SHA-256 of its actual bytes. Protect the inventory and older copies against modification or deletion by the live application's credentials.
2. Take the matching database dump during that pause. For physical recovery with continuous write-ahead log (WAL) archiving, start from a completed base backup and create a unique [named restore point](https://www.postgresql.org/docs/17/functions-admin.html#FUNCTIONS-ADMIN-BACKUP) during the pause instead. Record the cluster, timeline, base backup, target name, application version and media inventory together. Switch WAL segments and verify archival through that point before counting the pair as recoverable. A PostgreSQL backup taken by Barman covers database files. The separate recording copy is still required.
3. Restore into an isolated database and an empty, private bucket. For physical recovery, specify the [named recovery target](https://www.postgresql.org/docs/17/runtime-config-wal.html#RUNTIME-CONFIG-WAL-RECOVERY-TARGET). Replaying all available WAL could introduce references to later recordings. Wait for the database to accept connections and confirm the intended point was reached. Keep other clients and outbound integrations blocked.
4. [Check the exact inventory](#verify-the-offline-recording-inventory) against the protected copy. Run `quill_server --audit-media` against this pair using the matching application release. Investigate missing, changed and extra objects before proceeding. A later snapshot can contain every expected chunk **and pass the audit** while reporting extra untracked objects. Never replace a missing identity marker or run cleanup to force a match.
5. Review which access grants and deletions need reapplying. A lost device revoked after the backup can regain access. [Invalidate restored credentials](deploy.md#invalidate-credentials-on-an-isolated-restore) before opening the installation and review the impact on unfinished recordings. Check that old tokens fail, then sign in afresh and verify playback and seeking privately.

Run `python3 tests/server/unversioned_restore.py` with `quill_server` and matching PostgreSQL server and backup tools on `PATH`. Server CI runs this drill with local WAL archiving, private sockets and a synthetic loopback S3 endpoint. It covers missing and incorrect markers, missing and same-length corrupted chunks, a later copy with extra audio, restored credentials and byte-range playback. Rehearse your actual operator, archive credentials and object store separately with disposable data.

### Verify the offline recording inventory

Use `deployment/media_inventory.py` for a bucket bound to one PWQ database. It reads two sorted reports and a protected checksum on Linux or macOS, without contacting a bucket or loading the full inventory. Keep the three files private in trusted, quiescent directories, each a separate regular file with permissions `0400` or `0600`.

* At backup time, export the complete original inventory while writers are stopped. Record the SHA-256 of the finished TSV as a single lowercase hexadecimal line ending in LF. Keep that pin with the restore point in a separate trusted store. Never recalculate the pin from a suspected copy during recovery.
* Independently enumerate and read the copied objects, first to validate the backup and again from the isolated restored bucket. Walk all listing pages for `audio/` and `pwq/probe/`. Abort on any list or read error. Hash the actual bytes, including partial uploads. An ETag or a digest copied from a key cannot prove the object was read correctly.
* Use identical export rules for both TSVs. Sort by raw key bytes in ascending order. Write one ASCII record per key with no header. Separate the bucket-relative key, decimal byte count and lowercase SHA-256 with single tabs. End each record with LF. Include every chunk, any `.part` files and the single 16-byte identity marker. Resolve extra markers and unfamiliar objects before trusting a backup. Never filter out a row to make the check pass.

Run from the repository root after retrieving the protected pin separately.

```sh
python3 deployment/media_inventory.py original.tsv restored.tsv \
  --trusted-sha256-file /private/restore-points/original.sha256
```

Only exit status zero passes. The checker reports totals and refuses duplicate or malformed rows, missing or additional objects and altered data. It trusts the completeness of the export process and the source of the pin. Always follow with the [database recording audit](#audit-and-clean-up-recordings) before reopening the service.

### Estimate recording traffic

One synthetic four-hour, 16 kHz mono 16-bit WAV occupies 460,800,044 bytes. The desktop and browser clients upload 4 MiB chunks. The following counts come from a loopback test with one server replica, one track, no background probe and no network retries. Count each additional track separately. These numbers exclude HTTP headers and SQL traffic.

| Operation | Bucket requests | Recording bytes transferred |
| --- | --- | --- |
| Upload, including one identical client retry | 110 PUT | 460,800,044 |
| Read track metadata with HEAD | 0 | 0 |
| Play the complete recording | 110 GET | 460,800,044 |
| Seek to a 32 KiB clip within one full chunk | 1 GET | 4 MiB |
| Seek to a 32 KiB clip across two full chunks | 2 GET | 8 MiB |
| Six overlapping requests within the same full chunk on one replica | 1 GET | 4 MiB |
| Audit the recording alone | 1 LIST and 110 GET | 460,800,044 |

Every partial playback verifies the complete chunk against its recorded length and SHA-256. Overlapping readers on one replica share the active fetch. Each reader still undergoes its own permission check after storage I/O. A subsequent request reads storage again. Load balancing across replicas, retries or repeated non-overlapping seeks can increase traffic.

A healthy bound replica checks its 16-byte identity marker about once every 15 seconds, roughly 172,800 additional GETs per 30 days. A failed check retries after three seconds. Larger inventories can require multiple LIST pages. Cleanup audits both before and after deleting stale chunks. Budget for protected backups and retained superseded audio as well.

[Cloudflare's pricing](https://developers.cloudflare.com/r2/pricing/) counts PUT and LIST as Class A, GET as Class B and ordinary object deletes as free operations. Standard includes internet egress. Infrequent Access adds a retrieval charge. Check the separate compute provider's outbound charges for traffic from PWQ to storage and from PWQ to players.

## Workspace recording limits

Owners can open **Workspace settings → Workspace usage** in the browser to see member, session and track counts, recorded bytes, reservations and unfinished uploads. **Refresh usage** updates the figures. When reservations reach 80% of a limit, owners see a warning. Operators can [report pressure across workspaces](operations.md#monitor-recording-reservations). **Recording limit** takes a value in MiB (1,048,576 bytes). Zero prevents new uploads. Clear the field to remove the workspace limit. Every installation starts without a limit. An operator may set a [default for new workspaces](operations.md#default-recording-limit-for-new-workspaces).

The operator can set a separate ceiling with the matching server binary and database configuration. As the owner, use **Workspace usage → Advanced → Copy workspace ID**. The classic fallback lists the UUID under **Workspace usage**. For example, this sets a 10 GiB ceiling using Compose.

```sh
docker compose run --rm --no-deps server --set-recording-limit WORKSPACE_UUID 10737418240
```

Replace the number with `unlimited` to remove the operator ceiling. The lower limit applies immediately across all replicas. The operator and workspace limits are independent.

When multiple operators or automation can change a limit, guard against stale updates with `--if-current`. Read the previous `operator_limit` from the [usage report](operations.md#monitor-recording-reservations). Use `unlimited` for a JSON `null`. This example raises a 10 GiB ceiling to 20 GiB only if it still matches. A retry when already at the desired value succeeds without another audit record.

```sh
quill_server --set-recording-limit WORKSPACE_UUID 21474836480 --if-current 10737418240
```

- Starting an upload reserves the whole declared recording size once, even if the first chunk is small. Competing uploads cannot both reserve the last available space. HTTP 507 indicates the new upload would exceed the limit.
- Existing reservations can finish after the limit is lowered. Retries with the original upload ID reuse the reservation. A replacement needs room for the complete new version alongside the old recording. Lowering the cap never deletes data.
- Retained older versions and partial bytes in retired uploads count toward usage. [Audit and clean up](#audit-and-clean-up-recordings) stale reservations during maintenance. Account separately for temporary staging files, untracked objects, database storage, backups and bucket version history. The quota controls logical recording uploads and cannot prevent a disk from filling.

## Upload and play a track

When a browser upload loses a response, PWQ checks the accepted offset for that exact upload before continuing. It makes up to three attempts per chunk and stops on conflicts or lost access. Keep the tab open. Closing it discards the file selection. A new selection starts a separate upload.

In Sessions, the player starts compact on phones. Select **Expand player** beside the speed selector for the track picker, volume, skip buttons and selection brackets. Select **Collapse player** to keep the waveform, seek bar, playback controls and speed visible while reading. Switching layouts keeps the current track, position and marks. On taller screens, the compact player stays above the scrolling transcript.

During playback, choose **Set selection start** at the beginning of a passage and **Set selection end** at its end. Select the pencil to adjust either bracket in 0.1-second steps. **Play selection** plays the marked passage once. On a recording with a waveform overview, a moving line follows playback and shading shows the selected passage in both layouts. The markers are temporary and reset on a track change. They do not modify the recording. Keep the tab in the foreground for accurate stopping.

With copy access, **Export selection** saves a local WAV clip from a mono or stereo PCM WAV track. PWQ fetches at most 64 KiB of header data and 16 MiB of selected samples. Choose a shorter passage if the clip exceeds that limit. Export supports standard RIFF files with 16, 24 or 32-bit integer samples. It omits recording metadata.

With edit, copy and playback access to a completed session, choose the **Submit a job** checklist icon beside the selection controls. The Rewhisper draft pins the current recording and opens **Audio range** with both marks rounded to the nearest millisecond. Adjust the times or switch to Transcription and review the options before choosing **Submit**. Check [worker access to clips](#worker-access-to-clips) before sharing a recording. Open **Jobs** to monitor progress.

The following routes are relative to `/api/v1/workspaces/{workspace}/sessions/{campaign}/{session}`. Use a user bearer token with edit access to upload. Use a new random UUID for each upload, including replacements. Track names use up to 80 ASCII letters, digits, underscores or hyphens.

1. For a new track, use `If-None-Match: *`. For a replacement, read the current track's `ETag` with `HEAD audio/{track}` and send that exact quoted value as `If-Match` starting with the first chunk. The value is the current upload UUID. Missing conditions permit creation only. Never refresh the base ID to bypass a conflict.
2. Send `PUT audio/{track}` with the raw audio bytes. Set `Upload-Id` to the UUID, `Content-Range` to a value such as `bytes 0-1048575/3145728` and `Content-Type` to `audio/wav`, `audio/ogg`, `audio/mp4`, `audio/mpeg`, `audio/flac` or `audio/aiff`.
3. Continue from the returned `offset` until `complete` is true. After interruption, request `GET audio/{track}/uploads/{upload-id}` for the next byte. A missing upload returns 404. Replaying an identical chunk is safe. Conflicting bytes, skipped offsets or a replacement based on an older recording return 409. Check the current recording and decide whether to replace it. Progress returns 410 for retired uploads. Restart those from byte zero with a new ID and the same expected base.
4. Use `GET audio` to list completed tracks. `GET audio/{track}` supports a single byte range for seeking. `HEAD` returns the length and MIME type. The old recording stays available until its replacement finishes uploading.

Each chunk is limited to 8 MiB. Each upload accepts up to 131,072 chunks and 64 GiB in total. Prefer chunks of 1–8 MiB. Budget for a temporary local WAV file on the inference machine.

## Audit and clean up recordings

PWQ records an upload intent in PostgreSQL before writing each object. It checks the recording version, session and access again before committing the chunk. A failed commit leaves an intent for retry or cleanup. Playback verifies each chunk against the stored length and SHA-256 digest. An interrupt during playback can indicate a damaged chunk, a changed track or revoked access.

Run maintenance against the **same database and storage** as your server. Back up both first. Let current transfers finish and stop the server to obtain a consistent inventory. Keep PostgreSQL running. With the standard Compose deployment, run these commands from the directory containing `compose.yaml`.

```sh
docker compose stop server
docker compose run --rm --no-deps server --audit-media
```

The audit reads all recorded chunks, including older versions. Budget for the full read cost on object storage. It reports incomplete uploads, committed chunks, invalid manifests or objects, staged writes, superseded recordings and untracked objects. If validation fails, check the mounted volume and configuration, then restore missing or corrupt data from a matching backup. The audit does not repair recordings.

After reviewing the report, optionally run `docker compose run --rm --no-deps server --clean-media`. The command audits first, retires incomplete uploads idle for seven days, removes their chunks and clears abandoned staged writes older than seven days. It audits again after cleanup. An interrupted deletion retains its database record for retry. A failed preflight audit blocks removal.

Completed recordings, including superseded and withdrawn ones, are retained. Files without corresponding PWQ records, including possible orphans from earlier versions, are reported by count and left alone. There is no automatic deletion on startup. Restart with `docker compose start server`. When running the binary directly, the equivalent commands are `quill_server --audit-media` and `quill_server --clean-media`.

## Register a worker

Use a trusted machine. It receives the audio or prompt of each job it claims. Run it as an unprivileged user with a private temporary directory. Choose **Whisper and Rewhisper**, **Language model** or **All** according to what the machine can run.

1. Sign in as a workspace owner and choose **Workspace settings → Register worker**. Alternatively, send an authenticated `POST /api/v1/workspaces/{workspace}/workers` with the example JSON below. Use a login session for worker administration.
2. Save the returned `token` immediately as the worker's `PWQ_WORKER_TOKEN` secret. Keep it out of command history and logs.
3. Start the [Compose worker](deploy.md#optional-inference-worker) or build from source as shown below. It connects outbound to the server. No inbound worker port is needed.

```json
{"name":"Studio","capabilities":["whisper","rewhisper"]}
```

For a speech worker built from source, install FFmpeg and the whisper.cpp `whisper-cli` binary, provide `PWQ_WORKER_TOKEN` through your private environment and run from the repository root.

```sh
export PWQ_SERVER_URL=https://quill.example.org
export PWQ_WHISPER_MODEL=/models/ggml-small.en-q5_1.bin
export PWQ_REWHISPER_MODEL=/models/ggml-medium.en.bin
cargo run --locked --release --manifest-path crates/quill_worker/Cargo.toml
```

Set `PWQ_WHISPER_CLI` or `PWQ_FFMPEG` for executable paths outside `PATH`. Rewhisper falls back to `PWQ_WHISPER_MODEL` if its model is unset. `PWQ_OLLAMA_URL` defaults to `http://127.0.0.1:11434/api/generate`. An external URL sends the prompt to that provider. Both endpoints require HTTPS outside loopback. Append `-- --once` to the Cargo command to attempt one job and exit.

## Submit and review jobs

The **Jobs** page shows the selected session’s queued and running counts beside **Submit a job**. Under **Active jobs in other sessions**, select a session to review your jobs there. The list includes up to 64 other sessions in this campaign, oldest active job first. It includes only your own work on sessions and tracks you can still access. Changing sessions never resubmits work. When the queue and recording list are empty, **Share a recording** opens the audio controls inside Sessions.

The **Jobs** page checks for changes while visible. A server notification updates the queue promptly. If you miss one, the browser checks active jobs every five seconds and idle queues once a minute. Use the circular arrow (**Refresh**) to check immediately. These checks read job summaries and never repeat a submission.

In the browser open the session and choose **Jobs → Submit a job**. The job form checks whether a workspace worker advertised support for your task, model, hardware, time range and voice grouping within the past two minutes. It checks your choices locally against the same worker and refreshes the available combinations every 30 seconds while the form is open. This check sends no draft settings, audio or prompt. Busy workers can miss a check-in. You can still queue the job. Older servers show only the recent task types. The session jobs API exposes recent task types alongside the authorised history with `?summary=true&availability=true`. Each job has a heading for its task, track where applicable, status and session revision. Use your screen reader’s heading navigation to move between jobs. Controls follow the browser language.

In the hybrid interface, use **Audio range** to limit speech processing to part of the track. Read the [clip access warning](#worker-access-to-clips) before submitting. Open the worker and schedule row to choose CPU or GPU or to delay a job. Text prompts show scheduling only. Closing a row keeps the choices visible in its summary. Check the recording, model, voice grouping and any non-default settings before selecting **Submit**.

To use the API, send one of these JSON objects to `POST /api/v1/workspaces/{workspace}/sessions/{campaign}/{session}/jobs` with a user token that has edit access.

```json
{"kind":"whisper","track":"microphone"}
```

```json
{"kind":"rewhisper","track":"speaker"}
```

```json
{"kind":"llm","prompt":"Summarise the following public clue. The ferry docked at midnight."}
```

Each job keeps the session revision and, for speech, the exact upload ID. API callers can supply `version` and `upload_id` to reject a stale submission. The browser supplies these values. Changes to the transcript cancel pending jobs on that revision. Replacing a recording cancels pending jobs using the previous track. Submit a new job on the current version. Completed results retain their original version and input ID.

### Choose a model, range or schedule

The default speech job uses the whole track and a worker’s configured model. You can also choose **Small**, **Medium**, **Turbo** or **Large**. Set the corresponding `PWQ_WHISPER_SMALL_MODEL`, `PWQ_WHISPER_MEDIUM_MODEL`, `PWQ_WHISPER_TURBO_MODEL` or `PWQ_WHISPER_LARGE_MODEL` path on each worker that supports that choice. In Compose use paths inside the read-only `/models` mount. Set these explicitly even if one points at your default model. PWQ never downloads models for workers.

Choose **Any compatible worker** unless you need a particular machine class. For **GPU enabled**, use a worker with a GPU-enabled whisper.cpp build, compatible drivers and `PWQ_WORKER_GPU=1`. The supplied container runs on CPU. The label is an operator declaration and does not guarantee acceleration. The **CPU** selection disables GPU use in whisper.cpp. The workspace owner can check advertised model names and compute class in **Workspace settings → Workers**. The registered tasks always limit what a worker can claim. If no matching worker connects, the request stays queued. Upgrade every server replica before submitting targeted work, then upgrade the workers.

#### Worker access to clips

Enter a start and end in seconds to transcribe a clip. A blank start means zero. Timings in the result still use the original recording clock.

For standard mono 16 kHz, 16-bit PCM WAV recordings with a 44-byte header, PWQ Server restricts a timed job to that header and the selected samples. The worker skips FFmpeg. The server checks each resumed request against the same upload and time window. A request for the complete file under that lease receives HTTP 403. Cancellation or loss of access stops further reads.

**Only use workers trusted with the entire recording.** Other formats, including MP3 and WAV files with additional metadata, need the complete file before trimming. Jobs without a time range allow the complete recording. Older servers may allow the complete recording for any selection. Upgrade all replicas and workers before relying on clip limits.

To queue overnight work, set **Start no earlier than** in your browser's local time. You can close the tab after submitting. The server waits until that instant and a compatible worker is available. The API also accepts a Unix timestamp in milliseconds as `not_before_ms`. For example, this job requests seconds 45–90.

```json
{"kind":"rewhisper","track":"speaker","model":"turbo","compute":"gpu","start_ms":45000,"end_ms":90000}
```

### Optional speaker grouping

**For Discord, prefer [Craig](https://craig.chat/) and its separate track for each participant over diarisation.** Confirm which track belongs to each speaker. Let participants know before recording and before submitting any audio for remote processing. If PWQ already has speaker labels from desktop Discord capture, a calibrated tabletop microphone array or dedicated microphone tracks, keep those labels.

For a shared recording without reliable attribution, open **Jobs → Submit a job**, select **Transcription** or **Rewhisper**, choose the recording and enable **Group voices for this job (diarisation)**. This option starts off for every new request. Changing tracks clears it. A retry of the same request keeps its setting.

In **Review segments**, listen at a timestamp and compare the anonymous suggestions. **Speaker 1** identifies a possible group for this job only. Numbers can change between jobs. Overlap, rapid speaker changes and unclear matches leave a passage unlabelled. If you recognise a voice, edit the transcript yourself. Grouping never replaces speaker names or changes the transcript.

#### Configure a local diariser

The standard worker image does not bundle a diarisation model. A request with `"diarise":true` waits for a speech worker that advertises `diarisation` and the requested speech model. Operators can use the optional [Python adapter](https://github.com/vechs/power-word-quill/blob/main/scripts/diarise.py) on a source-built worker or in a custom worker image.

1. Install `pyannote.audio` in a dedicated Python environment. Follow the [Community-1 model card](https://huggingface.co/pyannote/speaker-diarization-community-1) to accept its terms and download the complete pipeline for offline use. Keep download credentials out of the running worker.
2. Put the executable `diarise.py` beside the downloaded model directory named `community-1`. Make the model readable by the worker account. Start the worker with the environment’s Python first on `PATH` and set `PWQ_DIARISER` to the absolute path of the executable. In a container these paths must be inside the container.
3. Test with a short synthetic recording and confirm that the job returns numbered groups. An adapter error fails the request. Cancel a waiting request and resubmit without grouping if the appropriate worker is unavailable.

A different trusted local executable can accept two positional arguments, the selected mono 16 kHz WAV and a destination JSON path. It runs with only `PATH` inherited. Restrict its network and filesystem access separately. The worker passes no transcript, roster or server tokens to the executable. Write a sorted array of at most 65,536 turns (8 MiB maximum) with positive durations in milliseconds relative to the clip and anonymous integer IDs from 1 to 64.

```json
[{"start_ms":100,"end_ms":2500,"speaker_number":1},{"start_ms":2600,"end_ms":3900,"speaker_number":2}]
```

The worker reports a segment’s optional `speaker_number` only when one turn covers more than half the segment and no other turn intersects it. The server rejects these group labels on jobs without explicit opt-in. Model output, original WAV and adapter files in the temporary job directory are discarded when work finishes. Only use an adapter you trust to handle audio privately.

### Track, cancel or retry

If the reply gets lost, the server may already have your job. After 30 seconds without confirmation, or when the connection fails, **Check jobs** replaces **Submit**. Copy any prompt you still need before checking. The browser looks up this exact submission, even if it has left the recent jobs list. A confirmed receipt closes the form and refreshes the list. If a receipt is not available yet, you can check again without resending the prompt. Closing the form does not cancel the job. Avoid creating a second job until you have checked for the first one. PWQ keeps no local copy of the prompt.

An unrelated queue update leaves your open review, playback and keyboard focus in place. PWQ refreshes affected cards if the recording changes or a comparison becomes unavailable. A session revision or access change can close the review.

**Jobs** shows your earlier tasks for this session that are running or ready to start. Other workers can pick them up concurrently. If you have completed comparable work, PWQ estimates processing time from your last eight successful runs on the same recording, task, model setting, hardware preference and range length. This excludes time waiting for a worker. Your first run has no estimate.

A scheduled job becomes eligible at its start time. If it still waits two minutes later, check that a connected worker supports its model and hardware settings. Other work can also delay a job. While **Jobs** is visible, PWQ checks at the next expected change and on return from a hidden tab.

**Interrupted** means the worker missed its deadline to check in. A compatible worker can claim a speech job again, up to three attempts in total. Once those are exhausted, or if the worker was processing a prompt, the next worker check marks the job failed. If no worker checks in, you can still cancel it. PWQ discards the original prompt when a worker accepts it, so a new language job needs a fresh prompt.

During processing the worker reports downloading, preparing audio or transcribing. Language model jobs show generating. **Cancel** retires the lease immediately. Work may continue briefly and cancellation cannot recall data already sent. **Retry now** queues a failed or cancelled speech job immediately with the same settings, even if originally scheduled for later. A changed recording, changed transcript or loss of edit access blocks the retry. Submit a new job after reviewing the new inputs. For language jobs, enter a fresh prompt. **Remove** deletes a finished job and its result.

### Review a speech result

Whisper and Rewhisper process a complete uploaded track or selected range in English. In **Jobs**, choose **Review segments** on a completed job. Use **Previous** and **Next** to page through the result. Select a timestamp or a timed word to play the original track from that point. **Uncertain passages** shows only segments with underlined words. Select a word to read its estimated confidence. PWQ uses the lowest token probability in the word and underlines scores below 65%. These estimates help prioritise review. A high score does not guarantee the correct spelling.

If you replace the track, PWQ keeps the original suggestions and disables playback from that result. Check any warning about the transcript revision before editing. Jobs never overwrite transcripts automatically. Open **Full text** to fetch the complete result for one job, including plain-text results from older workers and language models. Closing this section clears its text and cancels an unfinished request. If a fetch fails, close and reopen it to retry.

To apply individual corrections, choose **Review in editor** on the job. This link appears for timed microphone or speaker jobs when the editor is installed and the recording and session revision still match. The [browser editor](readers.md#review-worker-suggestions) rechecks the job and never substitutes another result if that job becomes unavailable. You can also open the session and choose **Review speech**. You can edit a suggestion before staging it. Publishing the draft requires a separate save.

#### Compare two speech runs

If two completed results use the same session revision, recording and track, open **Review segments** and choose **Compare another result**. The list includes recent runs with overlapping ranges. For example, you can compare a whole session decoded with Small against a short passage you asked Turbo to check. Opening the list does not send another job.

Choose **Differences** to see only passages with different wording. Each pair shows the first reading on the left and the other run on the right. Select either reading to play from its original timestamp. The comparison shows words returned by the two workers. It cannot recover alternatives that neither worker reported.

PWQ requires a match to cover more than half of each time span. It skips ambiguous or missing timings. If both runs provide only segment times for a passage, it compares whole segments. Word scores are estimates from separate decodes. Listen before deciding which reading to use. A comparison never applies a correction.

### Job API

`GET` on the jobs route lists the requesting user's 25 most recent jobs. An LLM receives only the supplied prompt, up to 128 KiB. The `result` text limit is 512 KiB. `DELETE` on the jobs route with `/{job-id}` appended removes a job and invalidates any outstanding lease.

### Recover a submission across replicas

After upgrading all replicas, give each new job a fresh random UUID in `operation_id` along with the current integer `version`. Speech requests must also supply the recording’s `upload_id`. Keep the operation ID until you confirm receipt. Existing callers that omit it still create a new job with every successful POST.

When a response is lost, read `GET job-receipts/{operation_id}` relative to the same session. The response contains only the job’s `id`, `version` and current `status`. This works for the original account with current permissions, even on a different replica or when the job has left the recent list. A 404 can mean pending, inaccessible, removed or unknown. It does not prove the server never received the job.

A repeated operation for that account and session cannot enqueue twice. Reusing a reserved ID returns 409 even if the payload differs or the original job has been removed. Recheck the receipt instead of generating another ID. Failed transactions release their reservation. The database keeps an identifier for spent operations for the lifetime of the session row, without any prompt or prompt digest. Removing the job clears the receipt’s job pointer. Use a new ID only when intentionally starting separate work.

### Review job results

The server library uses `GET jobs?summary=true` to omit result bodies from the job list. Request `GET jobs/{job-id}?result=true` for one completed job’s text, ID, version, track and upload ID. Both requests check the requesting account and its current permissions. The default list still includes `result` for existing clients.

Only the summary adds optional `queue_state` hints. Values are `scheduled` before eligibility, `waiting` after two eligible minutes and `expired` for an overdue lease. When present, `check_after_ms` is a relative delay from the database clock to the next expected change. These values are advisory. Refresh current status and permissions before acting.

The browser editor uses `GET jobs?speech=true` to list metadata for the latest 25 completed, timed speech results the requester can still access on the current revision and uploads. This omits result text, timing bodies and unrelated jobs. Keep checking the revision, upload, task and track before opening results, as older servers may ignore the query option.

Authorised submitters can request `GET jobs?summary=true&availability=true&preflight=true`. The response contains only distinct `offers` for the workspace from the last two minutes. Each offer combines task, model, compute class and optional diarisation from one compatible worker. A null compute class means a legacy worker, eligible only for default, full-track processing. A check-in never reserves capacity.

Use `POST jobs/{job-id}/cancel` to stop a queued or running job while keeping its record. Use `POST jobs/{job-id}/retry` for a failed or cancelled speech job. The list includes `earlier`, `phase`, `attempts`, `started_ms` and `estimate_seconds` when applicable.

When `has_speech` is true, use `GET jobs/{job-id}` relative to the session to fetch its timing detail separately. Only the requester with current session access can read the result. The response contains `id`, `version`, `track`, `upload_id`, `current_audio` and `segments`. Each segment has the following shape. Offsets are milliseconds from the start of the uploaded audio.

```json
{
  "start_ms": 450,
  "end_ms": 960,
  "text": "Ferry",
  "words": [{"start_ms": 470, "end_ms": 940, "text": "Ferry", "confidence": 0.82}]
}
```

A missing score appears as `null`. Segments without reliable word timing have an empty `words` array. Before playback, check `current_audio` and pin every range request to the original upload with `GET audio/{track}?upload_id={upload-id}` or the equivalent quoted `If-Match` header. A different upload returns 412.

A claim advertising `speech_version` 1 accepts an optional `speech` object alongside the worker's `result`. It contains the `upload_id` from the input ETag and the aligned `segments`. The completion request limit is 8 MiB. PWQ drops word details first and falls back to text if timings still exceed the limit. The worker uses whisper.cpp's full JSON locally and excludes its model path and machine details from the completion.

Workers renew their two-minute lease every 30 seconds. An interrupted speech job can be leased up to three times. To retire a worker, list `GET /api/v1/workspaces/{workspace}/workers`, then send `DELETE` to that route with `/{worker-id}` appended. This prevents new claims and invalidates running leases. It cannot recall data already sent.

Language jobs are single-use. PWQ keeps the prompt in the queue until a worker claims it, including while waiting for a scheduled start. The claim removes the prompt from the queue before replying to the worker. If that response is lost or the worker stops, the next worker poll after the lease expires marks the job failed. Submit a fresh prompt if needed. Removing the queue copy does not erase backups or data already sent to a worker.

During a download or a model request the worker continues to check its lease. A refused renewal stops the local operation and discards the staged result. Disconnecting from Ollama cannot guarantee that a remote model has stopped computing. Transient renewal and result delivery failures get two retries. A lost response to a claim or model request does not trigger an immediate replay.

After a network interruption or 45 seconds without data, the worker requests the next unwritten byte. It allows two retries without significant progress. Each additional 4 MiB of verified progress renews that allowance, up to eight retries for the transfer. The checkpoint stays in memory for the current lease. If the server withdraws access on a probe or resumed request, the worker discards the staged file and sends no result. The worker accepts the remaining bytes only if the upload ID, content type, size and exact range match the first response. A partial PCM download must also match the original clip’s end byte. It abandons the download after two hours in total. Temporary audio stays on that worker and is discarded when the job ends. A new lease starts a fresh download.

## Test in isolation

Put Node.js 24, `quill_server`, `quill_worker`, `initdb` and `pg_ctl` on `PATH` and run `python3 tests/server/media.py`. The test creates its own temporary PostgreSQL cluster on a private socket, starts a loopback server and exercises synthetic audio, seek requests, worker revocation, simulated speech timings, recording replacement and a simulated Ollama endpoint. It also runs the editor’s JavaScript client against that server to verify playback, speech review, retry after a lost response, two-tab conflicts and rejection of stale worker suggestions. It exercises the API client without launching a browser. Run `python3 tests/server/consistency.py` to also exercise concurrent operations and interrupted writes against a local directory and a synthetic S3 endpoint. Set `PWQ_WHISPER_MODEL` and install FFmpeg and whisper.cpp to also run both speech jobs on generated silence.

To measure object requests and bytes, include `psql` on `PATH` and run `python3 tests/server/object_reads.py --four-hours --require-shared`. Omit both flags for the regular small fixture. It generates synthetic audio, overlaps six readers using a short artificial storage delay, and checks permission revocation, recording replacement, damage, deletion and stale upload cleanup. The delay makes request counts comparable on a quiet machine. Elapsed times are local diagnostics.

To compare response sizes and request time, run `PWQ_PROFILE_JOB_LIST=1 python3 tests/server/media.py` with `PWQ_WHISPER_MODEL` unset. It generates 25 completed speech jobs with 3,600 synthetic segments each. The report shows response body bytes and median loopback request time over five reads of each list (full history, speech metadata, Jobs summary). This excludes speech decoding, browser rendering and network latency between machines.

Use `python3 tests/server/worker.py` for interrupted downloads, exact reconstruction across three interrupted 4 MiB transfers, revoked leases, incorrect resume ranges, changed recordings and transient request failures. A synthetic four-hour WAV test also counts the downloaded bytes when transcribing its last 30 seconds. Add `--slow` to hold a download open through a scheduled lease renewal and verify that cancellation interrupts it.

## Stopping a worker

SIGTERM or Ctrl+C stops new claims. The worker continues the current request, heartbeat and completion path for up to 30 seconds. Give the process at least 45 seconds to stop. The Compose worker overlay sets this grace period. A timeout leaves an uncertain result. Check the job receipt and lease before explicitly retrying. The worker never starts a replacement job while draining.
