import assert from "node:assert/strict"
import test from "node:test"
import {term, options, complete, searchData, bindFind} from "../../crates/quill_web/site/find.js"

test("complete a field after ?, with earlier syntax and quoted names preserved", () => {
    assert.equal(complete(" ?", term(" ?"), "actor:"), "actor:")
    const prefix = 'tag:ic OR (speaker:"Robin Lee" -actor:'
    const name = 'Captain (Red) "Blue" \\ @'
    const input = prefix + "cap"
    const part = term(input)
    const [choice] = options(part, [name])
    assert.equal(choice.label, name)
    assert.equal(complete(input, part, choice.value), prefix + JSON.stringify(name))
    assert.equal(term('"speaker:Lee"'), undefined)
    assert.equal(term('speaker:"actor:Lee'), undefined)
    assert.equal(term("actor:Captain "), undefined)
    assert.equal(options(term("actor:"), ["@actors"]).at(-1).value, '"@actors"')
})

test("grouped completions, case and numeric swatches", () => {
    const input = 'speaker:("Robin Lee" @g'
    assert.equal(complete(input, term(input), "@gm"), 'speaker:("Robin Lee" @gm ')
    assert.deepEqual(options(term("COLOR:3"), ["yellow", "orange", "red"]), [{value:"3",label:"3 · red"}])
    assert.deepEqual(options(term("tag:(ic na"), ["ic","narration"]), [{value:"narration"}])
    assert.deepEqual(options(term("is:f"), []), [{value:"flagged"}])
    assert.deepEqual(options(term("-source:mic"), []), [{value:"microphone"}])
})

test("data loads once per file after the last batch, retries failures and skips standalone files", async t => {
    let calls = 0, finish
    const ready = new Promise(resolve => { finish = resolve })
    const attached = []
    t.mock.method(globalThis, "fetch", async url => {
        calls++
        return {ok:calls !== 1, text:async () => url}
    })
    const load = searchData(true, ready, (...args) => attached.push(args))
    await assert.rejects(load(false))
    const pending = [load(false),load(false),load(true)]
    assert.equal(calls, 3)
    assert.deepEqual(attached, [])
    finish(true)
    await Promise.all(pending)
    await load(true)
    await searchData(false, ready, () => assert.fail())(false)
    assert.equal(calls, 3)
    assert.deepEqual(attached, [["./search.json",false],["./flags.json",true]])
})

test("a delayed Review Queue response cannot restore a stale expression", async () => {
    let finish
    const pending = new Promise(resolve => { finish = resolve })
    const applied = []
    const input = {value:"", setAttribute(){}, removeAttribute(){}}
    const menu = {replaceChildren(){}}
    bindFind({
        input, menu, plan:text => ({flags:text === "is:flagged"}),
        load:() => pending, apply:text => applied.push(text), report(){}, jump(){}
    })
    const enter = text => {
        input.value = text
        input.onkeydown({key:"Enter", preventDefault(){}})
    }
    enter("is:flagged")
    enter("tag:ic")
    finish()
    await new Promise(resolve => setImmediate(resolve))
    assert.deepEqual(applied, ["tag:ic"])
})
