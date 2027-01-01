// A dropped acknowledgement must not duplicate the accepted bytes.
import assert from 'node:assert/strict'
globalThis.addEventListener=()=>{}
const {sessionEffect}=await import('../../crates/quill_studio/site/session-host.js')
const n=4*1024*1024
const file=new Blob([new Uint8Array(n+1)],{type:'audio/wav'})
let picker
globalThis.document={createElement(){return picker={files:[file],click(){}}}}
globalThis.setTimeout=fn=>queueMicrotask(fn)
for(const outcome of ['accepted','retry','conflict','retired','denied','wrong-size','wrong-offset','cancelled']){
    const puts=[],events=[]
    let reads=0
    const send=(...args)=>events.push(args)
    globalThis.fetch=async(url,options)=>{
        assert.equal(options.mode,'same-origin')
        assert.equal(options.redirect,'error')
        assert.equal(options.headers.Authorization,'Bearer synthetic')
        if(options.method==='PUT'){
            assert.equal(options.headers['If-Match'],'"base"')
            assert.equal(options.headers['Upload-Id'],'current')
            puts.push(options.headers['Content-Range'])
            if(puts.length===1){
                if(outcome==='cancelled')await sessionEffect({kind:'s:stop'},send)
                if(outcome==='conflict')return new Response('',{status:409})
                throw new TypeError()
            }
            const last=options.body.size===1
            return Response.json({offset:last?n+1:n,size:n+1,complete:last})
        }
        assert(url.endsWith('/uploads/current'))
        reads++
        if(outcome==='retired'||outcome==='denied')return new Response('',{status:outcome==='retired'?410:403})
        return Response.json({offset:outcome==='retry'?0:outcome==='wrong-offset'?2:n,
            size:outcome==='wrong-size'?n+2:n+1,complete:false})
    }
    await sessionEffect({kind:'s:upload',upload:'current',path:'/audio/test',previous:'base'},send,'synthetic')
    await picker.onchange()
    assert.deepEqual(events.shift(),['s:uploaded','0'])
    assert.equal(reads,['cancelled','conflict'].includes(outcome)?0:1)
    if(outcome==='accepted'||outcome==='retry'){
        assert.equal(puts.length,outcome==='accepted'?2:3)
        if(outcome==='retry')assert.equal(puts[0],puts[1])
        assert.equal(puts.at(-1),'bytes '+n+'-'+n+'/'+(n+1))
        assert.deepEqual(events.at(-1),['s:uploaded','100'])
    }else{
        assert.equal(puts.length,1)
        assert.deepEqual(events,outcome==='cancelled'?[]:[['s:upload-error','']])
    }
}
