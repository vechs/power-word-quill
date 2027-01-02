// Project the public pack documents through the connector's actual template
// element and Foundry catalogue code. Only JS modules are served on loopback.
// Pack contents travel over the isolated browser pipe as data, never as code.
import { createReadStream, createWriteStream } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { once } from "node:events";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { withBrowser } from "../studio/browser.mjs";

const root = process.argv[2];
const modules = join(process.env.PWQ_CONNECTOR_DIR, "module");
const server = createServer(async (req, res) => {
  res.setHeader("Content-Security-Policy", "default-src 'none'; script-src 'self'");
  if (req.url === "/") return res.end("<!doctype html><title>Catalogue test</title><body>");
  if (/^\/[a-z-]+\.mjs$/.test(req.url)) {
    try {
      const code = await readFile(join(modules, req.url));
      res.setHeader("Content-Type", "text/javascript");
      return res.end(code);
    } catch { /* Fail closed on a missing module. */ }
  }
  res.writeHead(404).end();
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const out = createWriteStream(join(root, "live.jsonl"), {flags:"wx"});
try {
  await withBrowser("http://127.0.0.1:" + server.address().port + "/", async ({call,evaluate}) => {
    const glossary = JSON.parse(await readFile(join(root, "glossary.json"), "utf8"));
    await evaluate(`import("/catalogue-data.mjs").then(m => { window.project = m.mechanics; })`);
    const {result:{objectId}} = await call("Runtime.evaluate",{expression:"window"});
    const evaluateBatch = async docs => {
      const result = await call("Runtime.callFunctionOn", {
        objectId,
        functionDeclaration: `function (rows, labels) {
          window.game = {i18n:{localize:key => labels[key.split(".").at(-1)] ?? key}};
          return rows.map(row => window.project(row,true));
        }`,
        arguments:[{value:docs},{value:glossary}], returnByValue:true
      });
      if (result.exceptionDetails || result.result.value?.length !== docs.length)
        throw Error("Incomplete browser catalogue projection");
      return result.result.value;
    };
    let batch = [];
    async function flush() {
      const live = await evaluateBatch(batch.map(r => r.npc));
      for (const [i,row] of batch.entries()) {
        row.source = live[i];
        if (!out.write(JSON.stringify(row)+"\n")) await once(out,"drain");
      }
      batch = [];
    }
    for await (const line of createInterface({input:createReadStream(join(root, "corpus.jsonl"))})) {
      batch.push(JSON.parse(line));
      if (batch.length === 48) await flush();
    }
    if (batch.length) await flush();
  }, 1, 240000);
} finally {
  server.close();
  out.end();
  await once(out,"finish");
}
