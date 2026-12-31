// Exercise the actual download boundary without writing files or opening a window.
import assert from 'node:assert/strict'
globalThis.addEventListener = () => {}
const {sessionEffect} = await import('../../crates/quill_studio/site/session-host.js')

const clicked = []
globalThis.document = {
    createElement(tag) {
        assert.equal(tag,'a')
        return { click() { clicked.push(this) } }
    }
}
const timers = []
globalThis.setTimeout = (callback, delay) => {
    assert.equal(delay, 30000)
    timers.push(callback)
}
const data = 'A bell rang at midnight.'
const formats = {txt:'text/plain',md:'text/markdown',html:'text/html',vtt:'text/vtt',srt:'application/x-subrip',csv:'text/csv'}
for (const [ext,mime] of Object.entries(formats)) {
    await sessionEffect({kind:'s:download',ext,data})
    const link = clicked.pop()
    assert.equal(link.download,'PWQ-transcript.'+ext)
    const response = await fetch(link.href)
    assert.equal(response.headers.get('content-type'),mime+';charset=utf-8')
    assert.equal(await response.text(),data)
    timers.pop()()
    await assert.rejects(fetch(link.href))
}
for (const ext of ['exe','constructor','__proto__']) {
    await sessionEffect({kind:'s:download',ext,data})
}
assert.equal(clicked.length,0)

// Simulate a four-hour mono source without allocating the entire file.
globalThis.location=new URL('https://synthetic.invalid')
globalThis.Audio=class {
    set src(path){this.url=new URL(path,location).href}
    get src(){return this.url}
    async play(){}
    pause(){}
    removeAttribute(){}
    load(){}
}
const path='/workspaces/demo/sessions/coast/beacon/audio/mixed'
const size=44+4*60*60*32000
const capture=globalThis.fetch
const exportClip={kind:'s:clip',size,upload:'take',start:1000000,end:1000500,path}
for(const mode of ['ok','replaced','oversized','short','wrong-range','denied','cancelled','over-limit','stale']){
    const requests=[],errors=[]
    const send=(...args)=>errors.push(args)
    await sessionEffect({kind:'s:play',path,upload:'take',at:0,rate:100,volume:80},send)
    globalThis.fetch=async(url,{headers,redirect,mode:scope})=>{
        assert.equal(url.search,'?upload_id=take')
        assert.equal(headers.Authorization,'Bearer synthetic')
        assert.equal(headers['If-Match'],'"take"')
        assert.equal(scope,'same-origin')
        assert.equal(redirect,'error')
        requests.push(headers.Range)
        const [start,last]=headers.Range.slice(6).split('-').map(Number)
        const length=last-start+1
        const chunk=new Uint8Array(length)
        if(!start){
            const view=new DataView(chunk.buffer)
            chunk.set(new TextEncoder().encode('RIFF    WAVEfmt '))
            chunk.set(new TextEncoder().encode('data'),36)
            for(const [i,n] of [[4,size-8],[16,16],[24,16000],[28,32000],[40,size-44]])view.setUint32(i,n,true)
            for(const [i,n] of [[20,1],[22,1],[32,2],[34,16]])view.setUint16(i,n,true)
        }else chunk.fill(55)
        if(mode==='cancelled')await sessionEffect({kind:'s:stop'},send)
        return new Response(mode==='short'?chunk.subarray(0,length-1):chunk,{
            status:mode==='denied'?403:206,headers:{
                'Content-Type':'audio/wav','ETag':mode==='replaced'?'"other"':'"take"',
                'Content-Length':mode==='oversized'?length+1:length,
                'Content-Range':mode==='wrong-range'?'bytes 0-1/5':`bytes ${start}-${last}/${size}`
            }})
    }
    const effect={...exportClip}
    if(mode==='over-limit')effect.end+=1000000
    if(mode==='stale')effect.upload='unrelated'
    await sessionEffect(effect,send,'synthetic')
    if(mode==='ok'){
        assert.deepEqual(requests,['bytes=0-65535','bytes=32000044-32016043'])
        assert.deepEqual(errors,[])
        const link=clicked.pop()
        assert.equal(link.download,'PWQ-selection.wav')
        const response=await capture(link.href)
        const bytes=await response.arrayBuffer()
        assert.equal(bytes.byteLength,16044)
        assert.equal(new DataView(bytes).getUint32(40,true),16000)
        assert(new Uint8Array(bytes,44).every(b=>b===55))
        timers.pop()()
    } else {
        assert.equal(clicked.length,0)
        assert.deepEqual(errors,mode==='cancelled'?[]:[['s:clip-error','']])
        assert.equal(requests.length,mode==='stale'?0:1)
    }
}
