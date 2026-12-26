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

test("server playback pins the upload and requests a path-scoped grant only for a recorded offset",async t=>{
    let token = "test"
    globalThis.sessionStorage = {getItem:()=>token}
    t.after(()=>delete globalThis.sessionStorage)
    const calls = []
    t.mock.method(globalThis,"fetch", async(url,init)=>{
        calls.push(url)
        assert.equal(init.headers.Authorization,"Bearer test")
        if (url.endsWith("/listen")) {
            assert.equal(init.credentials,"same-origin")
            assert.equal(init.method,"POST")
            assert.ok(url.endsWith("/audio/speaker/listen"))
            return new Response(null,{status:204})
        }
        assert.equal(init.credentials,"omit")
        if (url.endsWith("/audio")) return Response.json([{track:"speaker",upload_id:id},{track:"../bad",upload_id:id}])
        const lines = sample()
        lines[0].source="Discord"
        return Response.json({name:"Trial",version:1,lines})
    })
    const remote = await openRemote(link)
    assert.deepEqual(await remote.recordings(),[{track:"speaker",upload_id:id}])
    await assert.rejects(remote.listen(1,"speaker"))
    await assert.rejects(remote.listen(0,"../bad"))
    assert.equal(await remote.listen(0),address(link)+"/audio/speaker?upload_id="+id)
    token="other"
    await assert.rejects(remote.listen(0))
    assert.equal(calls.length,3)
})

test("only scores from the original matching segment, revision and upload enter the snapshot",async t=>{
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    const job = {id,track:"microphone",upload_id:id,version:1,has_speech:true,kind:"whisper",status:"completed"}
    const line = {...sample()[0],source:"microphone"}
    const words = [{text:"Try",confidence:0.3},{text:"again",confidence:0.9}]
    const segment = {start_ms:550,end_ms:900,text:"Try again",words}
    let detail = {...job,current_audio:true,segments:[segment]}
    t.mock.method(globalThis,"fetch",async url=>{
        if(url.endsWith("/audio")) return Response.json([job])
        if(url.endsWith("/jobs?speech=true")) return Response.json([job])
        if(url.endsWith("/jobs/"+id)) return Response.json(detail)
        return Response.json({name:"Trial",version:1,lines:[line]})
    })
    const remote = await openRemote(link)
    assert.equal(JSON.parse(await remote.confidence()).words[0].confidence,0.3)
    for(const mismatch of [{version:2},{upload_id:"new"},{current_audio:false},
        {segments:[segment,segment]},{segments:[{...segment,start_ms:2000,end_ms:2400}]},
        {segments:[{...segment,text:"Not this"}]},{segments:[{...segment,words:[words[1]]}]}]){
        detail = {...job,current_audio:true,segments:[segment],...mismatch}
        assert.equal(await remote.confidence(),"")
    }
})

test("mixed score coverage survives an actor-only save while old revisions cannot donate scores",async t=>{
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    let revision=1, calls=0
    const line={...sample()[0], source:"Discord"}
    const segment={start_ms:510,end_ms:900,text:"Try again",words:[
        {text:"Try",confidence:0.2},{text:"again",confidence:null}
    ]}
    t.mock.method(globalThis,"fetch",async url=>{
        const job={id,version:revision,has_speech:true,kind:"whisper",status:"completed",track:"speaker",upload_id:id}
        if(url.endsWith("/edit"))return Response.json({version:++revision})
        if(url.endsWith("/audio"))return Response.json([job])
        if(url.endsWith("/jobs?speech=true"))return Response.json([{...job,version:1,id:id.replace(/2/g,"3")},job])
        if(url.endsWith("/jobs/"+id)){
            calls++
            return Response.json({...job,current_audio:true,segments:[segment]})
        }
        if(url.includes("/jobs/"))throw Error("Stale job")
        return Response.json({name:"Trial",version:revision,lines:[line]})
    })
    const remote=await openRemote(link)
    remote.edit(0,"Leo","Pilot","Try again","ic")
    assert.equal(await remote.save(),200)
    assert.deepEqual(JSON.parse(await remote.confidence()).words,[
        {text:"Try",confidence:0.2,corrected:false},{text:"again",confidence:null,corrected:false}
    ])
    segment.words[0].confidence=null
    assert.equal(await remote.confidence(),"")
    assert.equal(calls,2)
    remote.edit(0,"Leo","Pilot","Try once","ic")
    assert.equal(await remote.save(),200)
    segment.words[0].confidence=0.2
    segment.words[1].text="once"
    segment.text="Try once"
    assert.equal(await remote.confidence(),"")
})

test('a lost acknowledgement protects reverted fields and compares the server copy', async t=>{
    globalThis.sessionStorage={getItem:()=>'test'}
    t.after(()=>delete globalThis.sessionStorage)
    const lines=sample(), sent=[]
    let version=4
    t.mock.method(globalThis,'fetch',async(url,init)=>{
        if(!init.body)return Response.json({name:'Trial',version,lines})
        const data=JSON.parse(init.body)
        sent.push(data)
        if(sent.length===1){
            lines[0].actor='Pilot'
            version++
            throw Error('Connection interrupted after commit')
        }
        if(data.base!==version)return Response.json({version},{status:409})
        return Response.json({version:++version})
    })
    const remote=await openRemote(link)
    remote.edit(0,'Leo','Pilot','Try again','ic')
    await assert.rejects(remote.save)
    assert.ok(remote.unconfirmed && remote.dirty)
    assert.ok(remote.edit(0,'Leo','Mayor','Try again','ic'))
    assert.equal(await remote.save(),409)
    assert.notEqual(sent[0].operation_id,sent[1].operation_id)
    assert.deepEqual(sent[1].changes,[{id:'row',actor:'Mayor'}])
    const review=await remote.review()
    assert.equal(review.fields[0].theirs,'Pilot')
    assert.equal(review.fields[0].mine,'Mayor')
    assert.throws(review.resolve)
    review.fields[0].keep=true
    const draft=review.resolve()
    assert.equal(sent.length,2)
    assert.equal(await draft.save(),200)
    assert.ok(!draft.dirty && !draft.unconfirmed)
})

test('unchanged retries reuse the operation even after a timeout or malformed reply', async t=>{
    globalThis.sessionStorage={getItem:()=>'test'}
    t.after(()=>delete globalThis.sessionStorage)
    const sent=[]
    t.mock.method(globalThis,'fetch',async(url,init)=>{
        if(!init.body)return Response.json({name:'Trial',version:4,lines:sample()})
        sent.push(init.body)
        if(sent.length===1)return new Response(null,{status:504})
        if(sent.length===2)return Response.json({version:4})
        return Response.json({version:5})
    })
    const remote=await openRemote(link)
    remote.edit(0,'Leo','Pilot','Try again','ic')
    const saving=remote.save()
    assert.throws(()=>remote.edit(0,'Leo','Mayor','Try again','ic'))
    await assert.rejects(remote.save)
    assert.equal(await saving,504)
    assert.ok(remote.unconfirmed)
    await assert.rejects(remote.save)
    assert.ok(remote.dirty && remote.unconfirmed)
    assert.equal(await remote.save(),200)
    assert.ok(!remote.dirty && !remote.unconfirmed)
    assert.equal(sent.length,3)
    assert.equal(new Set(sent).size,1)
    await assert.rejects(remote.save)
})

test('refresh is read-only and tied to the same account, session and current revision',async t=>{
    let identity='initial'
    globalThis.sessionStorage={getItem:()=>identity}
    t.after(()=>delete globalThis.sessionStorage)
    const data={id,campaign_id:id,name:'Test',version:4,lines:sample()}
    let change={},late=false
    t.mock.method(globalThis,'fetch',async(url,init)=>{
        assert.equal(url,address(link))
        assert.equal(init.body,undefined)
        return {
            ok:true,
            async json(){
                if(late) identity='changed'
                return {...data,...change}
            }
        }
    })
    const draft=await openRemote(link)
    draft.edit(0,'Leo','Pilot','Try again','ic')
    for (change of [{id:'changed'},{campaign_id:'other'},{version:3}]) {
        await assert.rejects(draft.reload)
        await assert.rejects(draft.review)
        assert.ok(draft.dirty)
    }
    change={version:5}
    assert.equal((await draft.reload()).dirty,false)
    assert.ok(draft.dirty)
    late=true
    await assert.rejects(draft.reload)
    await assert.rejects(draft.reload)
    assert.ok(draft.dirty)
})
