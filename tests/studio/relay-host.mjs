// Browser-effect contract without a live player, relay or external clipboard.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
const source=await readFile(new URL('../../crates/quill_studio/site/account-host.js',import.meta.url))
let pagehide
globalThis.addEventListener=(name,callback)=>{if(name==='pagehide')pagehide=callback}
const {accountEffect}=await import('data:text/javascript;base64,'+source.toString('base64'))
let clipboard,socket
Object.defineProperty(globalThis,'navigator',{value:{clipboard:{writeText:v=>clipboard=v}}})
globalThis.WebSocket=class {
    constructor(url) { this.url=url;socket=this }
    send(message) { this.message=JSON.parse(message) }
    close() { this.closed=true }
    frame(value) { this.onmessage({data:JSON.stringify(value)}) }
}
const events=[]
const common={epoch:9,world:'coast',relay:'https://relay.example.org'}
const run=(action,options={}) => accountEffect({...common,...options,kind:'a:relay-'+action},(tag,value)=>{
    assert.equal(tag,'a:relay-notify')
    events.push(JSON.parse(value))
})
const snapshot={version:'0.2.11',generation:14,protocol:1,relay:common.relay,
    world:'coast',role:'player',library:true,time:Date.now(),unexpected:'never-forward'}
let report
navigator.clipboard.readText=async()=>report
for(const raw of ['private unrelated text',JSON.stringify({token:'private'}),
    'PWQ-CHECK '+JSON.stringify({...snapshot,time:Date.now()-310000})]){
    report=raw
    await run('check',{request:2})
    assert.deepEqual(events.pop(),{epoch:9,state:'setup-check',request:2,valid:false})
}
report='PWQ-CHECK '+JSON.stringify(snapshot)
await run('check',{request:3,world:'another'})
assert.deepEqual(events.pop(),{epoch:9,state:'setup-check',request:3,valid:true,version:'0.2.11',
    generation:14,protocol:1,relay:true,world:false,origin:null,gm:false,library:true})
await run('copy',{relay:'https://x@relay.example.org'})
assert.equal(events.pop().state,'error')
assert.equal(clipboard,undefined)
await run('copy')
assert.equal(events.pop().state,'paired')
const value=JSON.parse(clipboard)
assert.match(value.token,/^[a-f0-9]{64}$/)
assert.deepEqual(value,{pwq:1,relay:common.relay,world:common.world,token:value.token})
await run('start',{epoch:10})
assert.equal(events.pop().state,'closed')
assert.equal(socket,undefined)
await run('start')
assert.equal(socket.url,'wss://relay.example.org/v1/browser-events')
socket.onopen()
assert.deepEqual(socket.message,{world:common.world,token:value.token})
assert.equal(events.length,0)
socket.frame({ready:true,protocol:2})
assert.ok(socket.closed)
assert.equal(events.pop().state,'closed')
await run('start')
socket.onopen()
socket.frame({ready:true,protocol:1})
assert.equal(events.pop().state,'connected')
await run('align')
const sample=events.pop()
assert.equal(sample.state,'align')
assert.ok(Number.isSafeInteger(sample.roundtrip_ms) && sample.roundtrip_ms>=0)
socket.frame({user:'Robin',text:'Roll 7',kind:'check',total:7,d20:5,token:'private',id:'private'})
const {offset_ms,...event}=events.pop()
assert.ok(Number.isSafeInteger(offset_ms) && offset_ms>=0)
assert.deepEqual(event,{epoch:9,state:'event',user:'Robin',text:'Roll 7',event_kind:'check',total:7,d20:5})
await run('record',{enabled:true})
socket.frame({user:'Robin',text:'Roll 7',kind:'check',total:7,id:'event_1',token:'private'})
const capture=events.pop()
assert.equal(capture.event_id,'event_1')
assert.ok(!('token' in capture))
await run('record',{enabled:false})
socket.frame({user:'Robin',text:'Roll 7',kind:'check',total:7,id:'event_2'})
assert.ok(!('event_id' in events.pop()))
const live=socket
await run('library')
assert.equal(socket.url,'wss://relay.example.org/v2/browser-library')
socket.onopen()
assert.deepEqual(socket.message,{world:common.world,token:value.token})
socket.frame({ready:true,protocol:2})
assert.equal(events.pop().state,'library-ready')
await run('request',{request:{op:'list'}})
assert.deepEqual(socket.message,{op:'list'})
const data={op:'list',docs:[],truncated:false}
socket.frame(data)
assert.deepEqual(events.pop(),{epoch:9,state:'library',data})
await run('refresh')
await run('refresh')
await new Promise(resolve=>setTimeout(resolve,420))
assert.deepEqual(events.splice(0),[{epoch:9,state:'library-refresh'}])
live.frame({user:'Sam',text:'Roll 3'})
assert.equal(events.pop().state,'event')
await run('refresh')
await run('stop')
await new Promise(resolve=>setTimeout(resolve,420))
assert.ok(live.closed)
assert.ok(socket.closed)
socket.frame({user:'Robin',text:'Late'})
assert.equal(events.length,0)
await run('start')
assert.equal(events.pop().state,'closed')
await run('copy')
await run('library')
socket.onopen()
socket.frame({ready:true,protocol:2,directory:1})
await run('request',{request:{op:'list'}})
assert.deepEqual(socket.message,{op:'list',cursor:1})
const cursor='d'.repeat(64)
await run('request',{request:{op:'list',cursor}})
assert.deepEqual(socket.message,{op:'list',cursor})
pagehide()
assert.equal(events.pop().state,'suspended')
assert.ok(socket.closed)
await run('start')
assert.equal(events.pop().state,'closed')
console.log('Foundry browser relay setup, acknowledgment and teardown passed')
