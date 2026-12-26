// Exercise a rolling restart in replicas.py against disposable data.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { once } from "node:events";

const { first, second, password, monitor } = JSON.parse(readFileSync(0));
async function request(base, path, init) {
  const response = await fetch(base + path, {...init, signal: AbortSignal.timeout(4000)});
  assert.equal(response.status, 200);
  return response.json();
}
const { token } = await request(first, "/api/v1/login", {
  method: "POST", headers: {"Content-Type": "application/json"},
  body: JSON.stringify({username: "admin", password})
});
const [{ id: wid }] = await request(second, "/api/v1/workspaces", {
  headers: {Authorization: "Bearer " + token}
});

async function subscribe(host) {
  const channel = new WebSocket(host.replace("http:", "ws:") + "/api/v1/events");
  await once(channel, "open", {signal: AbortSignal.timeout(4000)});
  channel.send(JSON.stringify({token, wid}));
  const [hint] = await once(channel, "message", {signal: AbortSignal.timeout(4000)});
  assert.deepEqual(JSON.parse(hint.data), {type: "changed"});
  return channel;
}

const socket = await subscribe(second);
const closed = once(socket, "close", {signal: AbortSignal.timeout(5000)});
console.log("subscribed");
const [event] = await closed;
assert.equal(event.code, 1012);
assert.equal((await fetch(second + "/ready")).status, 503);
assert.equal((await fetch(second + "/health")).status, 204);
const gauges = await (await fetch(monitor + "/metrics")).text();
assert.match(gauges, /^pwq_draining 1$/m);
assert.match(gauges, /^pwq_readiness_failures_total\{reason="drain"\} [1-9]/m);
const reconnected = await subscribe(first);
reconnected.close();
