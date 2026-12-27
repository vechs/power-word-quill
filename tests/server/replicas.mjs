// Run through replicas.py so credentials and SQL fault injection are test-only.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readdirSync, readFileSync, renameSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";

const { first, second, password, database, monitor, media } = JSON.parse(readFileSync(0));
const sql = (statement) => execFileSync("psql",
  ["-XAtq", "-v", "ON_ERROR_STOP=1", database, "-c", statement], {encoding: "utf8"}).trim();
async function api(host, path, token, data, method = data ? "POST" : "GET", status = 200) {
  const headers = { "Content-Type": "application/json" };
  if (token) headers.Authorization = "Bearer " + token;
  const response = await fetch(host + "/api/v1" + path, {
    method, headers, body: JSON.stringify(data), signal: AbortSignal.timeout(8000)
  });
  assert.equal(response.status, status);
  if (status === 200) return response.json();
}
async function until(condition, label) {
  for (let n = 0; n < 160; n++) {
    if (condition()) return;
    await wait(50);
  }
  assert.fail(label);
}

for (const host of [first, second]) {
  assert.equal((await fetch(host + "/health")).status, 204);
  assert.equal((await fetch(host + "/ready")).status, 204);
  assert.equal((await fetch(host + "/metrics")).status, 404);
}
assert.equal((await fetch(monitor + "/api/v1/workspaces")).status, 404);

const admin = await api(first, "/login", null, {username: "admin", password});
const device = await api(second, "/devices", admin.token, {label: "Test phone"});
const [{ id: wid }] = await api(first, "/workspaces", device.token);
const { id: other } = await api(second, "/workspaces", admin.token, {name: "Independent"});
const ws = "/workspaces/" + wid;
const channel = new WebSocket(second.replace("http:", "ws:") + "/api/v1/events");
let hints = 0;
channel.addEventListener("open", () => channel.send(JSON.stringify({token: device.token, wid})));
channel.addEventListener("message", event => {
  assert.deepEqual(JSON.parse(event.data), {type: "changed"});
  hints++;
});
try {
  await until(() => hints === 1, "initial snapshot");
  const snapshot = {
    campaign_id: randomUUID(), id: randomUUID(), campaign: "Coast", name: "Voyage",
    live: false, revision: "1", operation_id: randomUUID(), base: 0, references: [], lines: []
  };
  const route = ws + "/sessions/" + snapshot.campaign_id + "/" + snapshot.id;
  sql("BEGIN; SELECT pg_notify('pwq_changes_v1', 'w:" + wid + "'); ROLLBACK;");
  await api(first, "/workspaces/" + other + "/publish", admin.token, snapshot, "PUT");
  await api(first, ws + "/publish", admin.token, snapshot, "PUT");
  await until(() => hints === 2, "change from a different replica");
  assert.equal((await api(second, route, device.token)).name, "Voyage");
  // Retrying through another replica preserves idempotence and sends no hint.
  await api(second, ws + "/publish", admin.token, snapshot, "PUT");
  await api(second, ws + "/publish", admin.token, {...snapshot, operation_id: randomUUID()}, "PUT", 409);
  await wait(200);
  assert.equal(hints, 2);

  // Simulate a database session interruption without losing the WebSocket.
  // The listener re-subscribes and forces a fresh catalogue read after the gap.
  const dropped = sql(`SELECT pg_terminate_backend(pid) FROM pg_stat_activity
      WHERE datname=current_database() AND state='idle'
        AND (query='LISTEN "pwq_changes_v1"' OR query LIKE '%pg_listening_channels()%')`);
  assert.equal(dropped, "t\nt");
  await until(() => hints === 3, "resync after PostgreSQL listener interruption");
  await api(first, ws + "/publish", admin.token,
            {...snapshot, base: 1, operation_id: randomUUID(), name: "Return"}, "PUT");
  await until(() => hints === 4, "resubscribed to changes");
  assert.equal((await api(second, route, device.token)).name, "Return");

  // One upload may advance on different replicas, including final notification.
  const track = route + "/audio/microphone";
  const upload = randomUUID();
  // 16 kHz mono PCM, with a chunk boundary inside the audio payload.
  const wav = new Uint8Array(60).fill(8, 52);
  wav.set(Buffer.from("UklGRjQAAABXQVZFZm10IBAAAAABAAEAgD4AAAB9AAACABAAZGF0YRAAAAA=", "base64"));
  for (const [host, start, end] of [[second, 0, 52], [first, 52, 60]]) {
    const res = await fetch(host + "/api/v1" + track, {
      method: "PUT",
      headers: { Authorization: "Bearer " + admin.token, "Content-Type": "audio/wav",
        "Content-Range": `bytes ${start}-${end - 1}/60`, "Upload-Id": upload },
      body: wav.slice(start,end)
    });
    assert.equal(res.status, 200);
    assert.equal((await res.json()).offset, end);
  }
  await until(() => hints === 5, "completed track");
  const audio = await fetch(second + "/api/v1" + track, {
    headers: { Authorization: "Bearer " + device.token }
  });
  assert.equal(audio.status, 200);
  assert.deepEqual(new Uint8Array(await audio.arrayBuffer()), wav);
  // Playback sends the first chunk, then the missing second chunk aborts
  // the body. The status counter alone cannot identify this failure.
  const directory = join(media, "audio", upload);
  const chunk = join(directory, readdirSync(directory).find(name => name.startsWith("52-")));
  renameSync(chunk, chunk + ".unavailable");
  try {
    await assert.rejects(async () => {
      const interrupted = await fetch(second + "/api/v1" + track, {
        headers: { Authorization: "Bearer " + device.token }, signal: AbortSignal.timeout(5000)
      });
      await interrupted.arrayBuffer();
    });
  } finally {
    renameSync(chunk + ".unavailable", chunk);
  }
  // Individual commits can arrive in bursts. One refresh covers every
  // committed change before it. Later writes still need a new hint.
  const start = hints;
  sql(("BEGIN; SELECT pg_notify('pwq_changes_v1', 'w:" + wid + "'); COMMIT;").repeat(64));
  await until(() => hints > start, "burst delivered");
  await wait(350);
  const refreshes = hints - start;
  assert.ok(refreshes < 64, "burst caused one catalogue refresh per edit");
  console.log("Refresh hints for 64 commits:", refreshes);
  const beforeEdit = hints;
  await api(first, ws + "/publish", admin.token,
            {...snapshot, base: 2, operation_id: randomUUID(), name: "Departure"}, "PUT");
  await until(() => hints > beforeEdit, "change after burst");
  assert.equal((await api(second, route, device.token)).name, "Departure");
  await api(first, "/devices/" + device.id, admin.token, undefined, "DELETE", 204);
  await until(() => channel.readyState === WebSocket.CLOSED, "cross-node revocation");
  await api(second, route, device.token, undefined, "GET", 401);
  assert.equal((await fetch(second + "/ready")).status, 204);
  const res = await fetch(monitor + "/metrics");
  assert.match(res.headers.get("Content-Type"), /text\/plain; version=0\.0\.4/);
  const text = await res.text();
  assert.match(text, /^pwq_event_disconnects_total 1$/m);
  assert.match(text, /^pwq_event_listener_up 1$/m);
  assert.match(text, /^pwq_db_max_connections 4$/m);
  assert.match(text, /^pwq_api_in_flight 0$/m);
  assert.match(text, /^pwq_api_dispatch_seconds_count [1-9]/m);
  const samples = text.match(/^pwq_api_dispatch_seconds_count (\d+)$/m)[1];
  assert.equal(text.match(/^pwq_api_dispatch_seconds_bucket\{le="\+Inf"\} (\d+)$/m)[1], samples);
  assert.match(text, /^pwq_db_connections [1-4]$/m);
  assert.match(text, /^pwq_http_responses_total\{class="4xx"\} [1-9]/m);
  assert.match(text, /^pwq_media_chunks_total\{operation="read"\} 4$/m);
  assert.match(text, /^pwq_media_chunks_total\{operation="write"\} 1$/m);
  assert.match(text, /^pwq_media_failures_total\{operation="read"\} 1$/m);
  assert.match(text, /^pwq_media_failures_total\{operation="write"\} 0$/m);
  for (const sensitive of [upload, media, password, admin.token, device.token, wid, snapshot.id, route]) {
    assert.ok(!text.includes(sensitive));
  }
  console.log("Cross-replica changes, isolation, recovery, media and device revocation passed");
} finally {
  channel.close();
}
