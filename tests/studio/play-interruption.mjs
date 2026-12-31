// Browser play() settles asynchronously, often after another transport action.
import assert from 'node:assert/strict'
globalThis.addEventListener=()=>{}
const {sessionEffect}=await import('../../crates/quill_studio/site/session-host.js')
const pending=[],errors=[]
globalThis.Audio=class {
    paused=true
    duration=25
    play() {
        this.paused=false
        return new Promise((resolve,reject)=>pending.push({resolve,reject}))
    }
    pause() {
        this.paused=true
        this.onpause?.()
    }
    removeAttribute(){}
    load(){}
}
const send=(kind,value)=>{if(kind==='s:media-error')errors.push(value)}
const play=upload=>sessionEffect({kind:'s:play',volume:100,rate:100,upload,at:0,path:'/synthetic'},send)
const toggle=()=>sessionEffect({kind:'s:toggle'},send)
const abort=new DOMException('Interrupted','AbortError')
const first=play('first')
await toggle()
pending.shift().reject(abort)
await first
assert.deepEqual(errors,[])
const second=toggle()
await toggle()
const third=toggle()
pending.shift().reject(abort)
pending.shift().resolve()
await Promise.all([second,third])
assert.deepEqual(errors,[])
const previous=play('old')
const next=play('new')
pending.shift().reject(new DOMException('Failure','NotSupportedError'))
pending.shift().reject(new DOMException('Failure','NotSupportedError'))
await Promise.all([previous,next])
assert.deepEqual(errors,['new'])
