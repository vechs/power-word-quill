// Called by media.py against its disposable loopback server only. Exercise
// the same client used by the WASM editor, including its real wire format.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {openRemote} from "../../crates/quill_web/site/server.js"

const {base, token, workspace, campaign, session, upload} = JSON.parse(readFileSync(0,"utf8"))
assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/)
const search = new URLSearchParams({workspace,campaign,session})
const network = globalThis.fetch
let signedIn = true, cookie, dropReply = false
globalThis.sessionStorage = {getItem:key => signedIn && key === "pwq.token" ? token : null}
globalThis.fetch = async (path,options) => {
    const url = new URL(path,base)
    assert.equal(url.origin,base)
    const response = await network(url,options)
    if (path.endsWith("/listen")) {
        assert.equal(options.credentials,"same-origin")
        cookie = response.headers.get("set-cookie")?.split(";")[0]
    }
    if (dropReply && path.endsWith("/edit/speech")) {
        dropReply = false
        assert.equal(response.status,200)
        await response.arrayBuffer()
        throw Error("Simulated interrupted reply")
    }
    return response
}

const open = () => openRemote(search)
const line = async () => JSON.parse((await open()).text)
const current = await open()
assert.deepEqual((await current.recordings()).map(t=>t.upload_id),[upload])
const path = await current.listen(0)
assert.ok(cookie)
assert.equal(path,`/api/v1/workspaces/${workspace}/sessions/${campaign}/${session}/audio/microphone?upload_id=${upload}`)
const sound = await network(base+path,{headers:{Cookie:cookie,Range:"bytes=0-11"}})
assert.equal(sound.status,206)
assert.equal(Buffer.from(await sound.arrayBuffer()).toString("ascii",0,4),"RIFF")

const history = await current.speechJobs()
assert.equal(history.length,1)
assert.equal(history[0].upload_id,upload)
const proposal = await current.proposals(history[0])
assert.equal(proposal.changes.length,1)
assert.throws(()=>proposal.stage(),/No changes/)
proposal.changes[0].keep = true
const staged = proposal.stage(), stale = proposal.stage()
assert.equal((await line()).text,"The fairy")
dropReply = true
await assert.rejects(staged.save(),/Simulated interrupted reply/)
assert.ok(staged.unconfirmed && staged.dirty)
assert.equal((await line()).text,"The ferry")
assert.equal(await staged.save(),200)
assert.ok(!staged.unconfirmed && !staged.dirty)
assert.deepEqual(await staged.speechJobs(),[])

// Two tabs opened at the same revision. Reconciliation must preserve the
// other tab's non-conflicting fields and require a choice for the actor.
const first = await open(), second = await open()
first.edit(0,"Alex","Guide","The ferry departs","ic")
second.edit(0,"Alex","Captain","The ferry","ic")
assert.equal(await first.save(),200)
assert.equal(await second.save(),409)
const review = await second.review()
assert.throws(()=>review.resolve(),/Unresolved conflict/)
assert.equal(review.fields.length,1)
const [actor] = review.fields
assert.equal(actor.key,"actor")
assert.equal(actor.theirs,"Guide")
actor.keep = true
const replacement = review.resolve()
assert.equal((await line()).actor,"Guide")
assert.equal(await replacement.save(),200)
assert.equal((await line()).actor,"Captain")
assert.equal((await line()).text,"The ferry departs")
// A job from a previous revision must never be rebased like a manual edit.
assert.equal(await stale.save(),412)
await assert.rejects(stale.review(),/Stale review/)
assert.equal((await line()).text,"The ferry departs")
signedIn = false
assert.equal(replacement.active,false)
await assert.rejects(replacement.listen(0))
console.log("Editor playback, reviewed speech, lost reply and two-tab reconciliation passed")
