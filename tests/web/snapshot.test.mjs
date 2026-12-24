import assert from "node:assert/strict"
import test from "node:test"
import { batches } from "../../crates/quill_web/site/snapshot.js"

const encode = text => new TextEncoder().encode(text)
const source = (...chunks) => new ReadableStream({
    start(controller) {
        for (const chunk of chunks) controller.enqueue(chunk)
        controller.close()
    }
})

test("publish a first page before the entire feed, then bound the work per batch", async () => {
    const line = '{"text":"harbour"}\n'
    let controller
    const stream = new ReadableStream({start(c) { controller = c }})
    const rows = batches(stream)
    controller.enqueue(encode(line.repeat(32)))
    assert.equal((await rows.next()).value, line.repeat(32))
    controller.enqueue(encode(line.repeat(1025)))
    controller.close()
    const rest = []
    for await (const part of rows) rest.push(part.length / line.length)
    assert.deepEqual(rest, [512, 512, 1])
})

test("handle fragments at every byte of multilingual text", async () => {
    const text = '{"text":"Café 船旅"}\n{"text":"⛵"}\n'
    const bytes = encode(text)
    for (let i = 0; i <= bytes.length; i++) {
        const parts = []
        for await (const part of batches(source(bytes.slice(0, i), bytes.slice(i)))) {
            assert.ok(part.endsWith("\n"))
            parts.push(part)
        }
        assert.equal(parts.join(""), text)
    }
})

test("a truncated line or invalid UTF-8 cannot become a complete snapshot", async () => {
    for (const data of [encode("partial"), new Uint8Array([0xff, 10])]) {
        const rows = batches(source(encode("complete\n"), data))
        assert.equal((await rows.next()).value, "complete\n")
        await assert.rejects(rows.next())
    }
})
