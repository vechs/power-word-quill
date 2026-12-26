import {test} from 'node:test'
import assert from 'node:assert/strict'
import {address, feed, corrections, openRemote} from '../../crates/quill_web/site/server.js'

const id = '12345678-1234-1234-1234-123456789012'
const link = '?workspace='+id+'&campaign='+id+'&session='+id
const sample = () => [
    {id:"row", text:"Try again", speaker:"Leo", actor:"Mayor", tag:"ic", time:"12:13:54", start_ms:1200, recording_offset_ms:500},
    {id:"event", text:"Rolled", speaker:"Morgan", actor:null, tag:"unclassified", time:"12:13:56", foundry:true}
]

test('same-origin server path and read-only Foundry records',()=>{
    assert.throws(()=>address(link.replace(id,'../oops')))
    assert.equal(address(link),'/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id)
    const [speech, event]=feed(sample()).trim().split('\n').map(s=>JSON.parse(s))
    assert.equal(speech.recording_offset_ms,500)
    assert.equal(speech.start_ms,1200)
    assert.equal(event.type,"foundry")
    assert.equal(event.foundry.user,"Morgan")
    assert.equal(event.recording_offset_ms,null)
})

test('coalesces edits and retries safely',()=>{
    const c = corrections(sample())
    assert.throws(()=>c.edit(1,"Morgan","","Roll","ic"))
    c.edit(0,"Leo","Mayor","Try once","ic")
    c.edit(0,"Leo","","Try twice","ic")
    const op=c.request(5)
    assert.deepEqual(op,c.request(5))
    assert.deepEqual(op.changes,[{id:"row",actor:null,text:"Try twice"}])
    c.commit()
    assert.equal(c.edit(0,"Leo","","Try twice","ic"),false)
})

test('conflict preserves edits and does not lose base version',async t=>{
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    let status = 409
    const requests = []
    t.mock.method(globalThis,'fetch',async (url,init)=>{
        assert.equal(init.headers.Authorization,'Bearer test')
        assert.equal(init.redirect,'error')
        if (!init.body) return Response.json({name:'Trial',version:12,lines:sample()})
        requests.push(JSON.parse(init.body))
        return Response.json({version:13},{status})
    })
    const remote = await openRemote(link)
    remote.edit(0,"Leo","Mayor","Try again","ooc")
    assert.equal(await remote.save(),409)
    status = 200
    assert.equal(await remote.save(),200)
    assert.deepEqual(requests[0],requests[1])
    assert.equal(requests[0].base,12)
    assert.equal(remote.edit(0,"Leo","Mayor","Try again","ooc"),false)
})

test('review resolves fields by ID and requires a separate save on the new version', async t => {
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    let version = 1
    const writes = []
    t.mock.method(globalThis, "fetch", async (url, init) => {
        if (init.body) {
            writes.push(JSON.parse(init.body))
            return Response.json({version:3}, {status:writes.length===1?409:200})
        }
        const lines = sample()
        if (version===2) {
            lines[0].actor = "Pilot"
            lines[0].text = "Newer text"
            lines.reverse()
        }
        return Response.json({name:"Trial",version,lines})
    })
    const original = await openRemote(link)
    original.edit(0,"Leo","Mayor","My edit","ooc")
    version = 2
    assert.equal(await original.save(),409)
    const review = await original.review()
    assert.throws(review.resolve,/Unresolved/)
    const clash = review.fields.find(f=>f.key==="text")
    assert.equal(clash.theirs,"Newer text")
    clash.keep = true
    const merged = review.resolve()
    assert.equal(merged.dirty,true)
    const row = JSON.parse(merged.text.trim().split("\n")[1])
    assert.equal(row.actor,"Pilot")
    assert.equal(row.text,"My edit")
    assert.equal(row.tag,"ooc")
    assert.equal(writes.length,1)
    assert.equal(await merged.save(),200)
    assert.equal(writes[1].base,2)
    assert.notEqual(writes[1].operation_id,writes[0].operation_id)
    assert.deepEqual(writes[1].changes,[{id:"row", text:"My edit", tag:"ooc"}])
})

test('deleted and newly protected events cannot be restored by a conflict choice', async t=>{
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    let lines = sample()
    t.mock.method(globalThis,"fetch", async()=>Response.json({name:"Trial",version:1,lines}))
    const remote = await openRemote(link)
    remote.edit(0,"Leo","Mayor","My edit","ic")
    for (lines of [sample().slice(1),[{...sample()[0],source:"Foundry"}]]) {
        const review = await remote.review()
        assert.ok(review.fields[0].missing)
        review.fields[0].keep = true
        assert.throws(review.resolve)
        review.fields[0].keep = false
        assert.equal(review.resolve().dirty,false)
    }
})
