import assert from 'node:assert/strict'
import {test} from 'node:test'
import {openRemote} from '../../crates/quill_web/site/server.js'
import {proposals,comparable,compareSpeech} from '../../crates/quill_web/site/speech.js'

const id='12345678-1234-1234-1234-123456789012'
const path='?workspace='+id+'&campaign='+id+'&session='+id
const job={id,kind:'rewhisper',version:1,upload_id:id,track:'speaker',status:'completed',has_speech:true}
const line={id:'a',tag:'ic',time:'21:02:20',start_ms:10400,recording_offset_ms:500,
    duration_ms:1200,speaker:'Robin',source:'Discord',text:'The fairy',actor:'Guide'}
const segment={start_ms:505,end_ms:1650,text:' The ferry',words:[]}

test('only one-to-one timed speech may be reviewed, using recording time after pauses',()=>{
    const rows=[line,{...line,foundry:true},{...line,source:'Microphone'}]
    const {changes}=proposals(rows,'speaker',[segment])
    assert.equal(changes.length,1)
    assert.equal(changes[0].index,0)
    assert.equal(changes[0].text,'The ferry')
    for(const [lines,segments,track] of [
        [rows,[segment],'mixed'],
        [[line,line],[segment]],
        [[{...line,recording_offset_ms:null}],[segment]],
        [[{...line,duration_ms:null}],[segment]],
        [[line],[segment,segment]],
        [[line],[{...segment,start_ms:0,end_ms:500}]],
        [[line],[{...segment,start_ms:1200}]],
        [[line],[{...segment,end_ms:800}]],
        [[line],[{...segment,end_ms:1450},{...segment,start_ms:1450}]],
        [[{...line,duration_ms:950},{...line,recording_offset_ms:1450}],[segment]],
        [[{...line,source:'Foundry'}],[segment]]
    ]){
        assert.deepEqual(proposals(lines,track||'speaker',segments),{changes:[],skipped:segments.length})
    }
    assert.deepEqual(proposals(rows,'speaker',[{...segment,text:' The   fairy '}]),{changes:[],skipped:0})
})

function service(t){
    const state={writes:[],detail:{...job,current_audio:true,segments:[segment,
        {...segment,start_ms:2200,end_ms:3400,text:'Moored'}]},status:200}
    globalThis.sessionStorage = {getItem:()=>"test"}
    t.after(()=>delete globalThis.sessionStorage)
    t.mock.method(globalThis,'fetch',async(url,options)=>{
        if(url.endsWith('/audio'))return Response.json([job])
        if(url.endsWith('/jobs?speech=true'))return Response.json([
            {...job,upload_id:'wrong'},{...job,version:2},{...job,kind:'llm'},{...job,status:'queued'},
            {...job,has_speech:false},{...job,track:'microphone'},{...job,result:'private'}])
        if(url.includes('/jobs/'))return Response.json(state.detail)
        if(options.method==='POST'){
            assert.ok(url.endsWith('/edit/speech'))
            state.writes.push(JSON.parse(options.body))
            return Response.json({version:2},{status:state.status})
        }
        return Response.json({name:'Voyage',version:1,lines:[line,
            {...line,id:'b',recording_offset_ms:2200,text:'Moved'}]})
    })
    return state
}

test('explicit review creates an editable private draft and a separate job-bound save', async t=>{
    const state=service(t)
    const session=await openRemote(path)
    const history=await session.speechJobs()
    assert.deepEqual(history.map(j=>j.id),[job.id])
    assert.ok(!('result' in history[0]))
    const preview=await session.proposals(job)
    assert.throws(preview.stage)
    preview.changes[1].keep=true
    preview.changes[1].text='Moored.'
    const draft=preview.stage()
    assert.equal(draft.dirty,true)
    assert.equal(JSON.parse(draft.text.split('\n')[0]).text,line.text)
    assert.equal(JSON.parse(draft.text.split('\n')[1]).text,'Moored.')
    assert.equal(JSON.parse(session.text.split('\n')[1]).text,'Moved')
    await assert.rejects(draft.speechJobs)
    draft.edit(1,'Robin','Pilot','Moored.','ic')
    assert.deepEqual(state.writes,[])
    state.status=409
    assert.equal(await draft.save(),412)
    await assert.rejects(draft.review)
    state.status=200
    assert.equal(await draft.save(),200)
    assert.equal(state.writes.length,2)
    assert.deepEqual(state.writes[0],state.writes[1])
    const {operation_id,...payload}=state.writes[1]
    assert.ok(operation_id)
    assert.deepEqual(payload,{base:1,job_id:id,track:'speaker',upload_id:id,
        changes:[{id:'b',actor:'Pilot',text:'Moored.'}]})
})

test('replaced audio, mismatched details and late results never override a draft',async t=>{
    const state=service(t)
    const original=state.detail
    const remote=await openRemote(path)
    for(const change of [{current_audio:false},{id:'wrong'},{track:'mixed'},{version:9},{upload_id:'new'}]){
        state.detail={...original,...change}
        await assert.rejects(remote.proposals(job))
    }
    state.detail=original
    const preview=await remote.proposals(job)
    preview.changes[0].keep=true
    remote.edit(0,'Robin','Captain',line.text,line.tag)
    assert.throws(preview.stage)
    assert.deepEqual(state.writes,[])
})

test('toolbar and linked reviews share one catalogue read, retry failed loads and cancel obsolete requests', async t=>{
    let active=true,first=true,reads=0
    globalThis.sessionStorage={getItem:()=>active?'test':null}
    t.after(()=>delete globalThis.sessionStorage)
    t.mock.method(globalThis,'fetch',async(url,options)=>{
        assert.ok(options.signal)
        options.signal.throwIfAborted()
        if(url.endsWith('/audio')){
            reads++
            if(first)throw Error('interrupted')
            return Response.json([job])
        }
        if(url.endsWith('/jobs?speech=true'))return Response.json([job])
        if(url.endsWith('/jobs/'+id))return Response.json({...job,current_audio:true,segments:[segment]})
        return Response.json({name:'Voyage',version:1,lines:[line]})
    })
    const session=await openRemote(path)
    const failed=await Promise.allSettled([session.recordings(),session.speechJobs()])
    assert.ok(failed.every(item=>item.status==='rejected'))
    assert.equal(reads,1)
    first=false
    const [,history]=await Promise.all([session.recordings(),session.speechJobs()])
    assert.equal(reads,2)
    assert.equal(history.length,1)
    const cancelled=new AbortController()
    cancelled.abort()
    await assert.rejects(session.proposals(history[0],cancelled.signal),{name:'AbortError'})
    assert.equal((await session.proposals(history[0])).changes.length,1)
    active=false
    await assert.rejects(session.recordings,/Account changed/)
})

test('alternate runs must match both the original isolated line and the primary interval',()=>{
    const alternate={...job,id:crypto.randomUUID(),start_ms:100,end_ms:2000}
    for(const change of [{id:job.id},{version:2},{upload_id:'other'},{track:'microphone'},{start_ms:2000}]){
        assert.ok(!comparable({...job,end_ms:2000},{...alternate,...change}))
    }
    const original=[{...line,recording_offset_ms:500,duration_ms:1000}]
    const {changes}=proposals(original,'speaker',[{...segment,start_ms:100,end_ms:1100}])
    assert.equal(changes.length,1)
    const compare=segments=>compareSpeech(changes,original,'speaker',segments)
    // Both are individually close enough to the transcript, but span
    // different parts of the recording and must not be compared.
    assert.equal(compare([{...segment,start_ms:900,end_ms:1900}]).matches.size,0)
    assert.equal(compare([segment,segment]).matches.size,0)
    const identical=compare([{...segment,start_ms:110,end_ms:1120}])
    assert.equal(identical.matches.get(0),'The ferry')
    assert.deepEqual(identical.differences,[])
})

test('the second run can agree with the transcript, but cannot change a checked edit or its source',async t=>{
    const state=service(t)
    const session=await openRemote(path)
    const review=await session.proposals(job)
    const change=review.changes[0]
    change.suggested=change.text
    change.text='Checked spelling'
    change.keep=true
    const other={...job,id:crypto.randomUUID()}
    await assert.rejects(review.compare(other),/Stale review/)
    state.detail={...other,current_audio:true,segments:[{...segment,text:line.text}]}
    const compared=await review.compare(other)
    assert.deepEqual(compared.differences,[0])
    assert.equal(compared.matches.get(0),line.text)
    assert.equal(state.writes.length,0)
    const draft=review.stage()
    assert.equal(await draft.save(),200)
    assert.equal(state.writes[0].job_id,id)
    assert.deepEqual(state.writes[0].changes,[{id:line.id,text:'Checked spelling'}])
})
