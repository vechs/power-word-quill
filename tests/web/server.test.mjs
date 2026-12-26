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
