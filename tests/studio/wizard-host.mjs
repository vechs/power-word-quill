// Exercise the real, isolated browser wizard effect with synthetic WebSockets.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
const source=await readFile(new URL('../../crates/quill_studio/site/account-host.js',import.meta.url))
let pagehide
globalThis.addEventListener=(name,cb)=>{if(name==='pagehide')pagehide=cb}
const {accountEffect,catalogueRead}=await import('data:text/javascript;base64,'+source.toString('base64'))
let socket,requests=0
globalThis.WebSocket=class {
    constructor(url) { this.url=url;socket=this;requests++;this.messages=[] }
    send(message) { this.messages.push(JSON.parse(message)) }
    close() { this.closed=true }
    frame(value) { this.onmessage({data:JSON.stringify(value)}) }
}
const outcomes=[]
const send=(tag,value)=>{assert.equal(tag,'a:wizard-status');outcomes.push(JSON.parse(value))}
const draft={kind:'item',name:'Sea glass'}
const token='a'.repeat(64),world='coast',epoch=4
const run=(name,o={})=>accountEffect({kind:'a:wizard-'+name,epoch,relay:'https://relay.example',token,draft,world,...o},send)
await run('open')
await run('send',{relay:'https://user@relay.example'})
assert.equal(requests,0)
assert.deepEqual(outcomes.pop(),{epoch,status:'unavailable'})
await run('send')
assert.equal(socket.url,'wss://relay.example/v2/browser-wizard')
socket.onopen()
assert.deepEqual(socket.messages,[{world,token}])
socket.frame({op:'ready'})
assert.deepEqual(socket.messages[1],{op:'wizard',draft})
socket.frame({op:'result',status:'created',unexpected:'excluded'})
assert.deepEqual(outcomes.pop(),{epoch,status:'created'})
assert.ok(socket.closed)
await run('send')
socket.onopen()
socket.frame({op:'ready'})
socket.frame({op:'result',status:'reused'})
assert.deepEqual(outcomes.pop(),{epoch,status:'reused'})
assert.ok(socket.closed)
await run('send')
socket.onopen()
socket.frame({op:'ready'})
socket.onclose()
assert.deepEqual(outcomes.pop(),{epoch,status:'failed'})
assert.equal(requests,3)
for(const status of ['partial','conflict','unknown']) {
    const encounter={kind:'encounter',name:'The crossing'}
    const before=requests
    await run('send',{draft:encounter})
    socket.onopen()
    socket.frame({op:'ready'})
    socket.frame({op:'result',status,detail:'excluded'})
    socket.frame({op:'result',status:'created'})
    assert.deepEqual(outcomes.pop(),{epoch,status:status==='unknown'?'failed':status})
    assert.ok(socket.closed)
    assert.equal(requests,before+1)
    assert.deepEqual(socket.messages,[{world,token},{op:'wizard',draft:encounter}])
    assert.equal(outcomes.length,0)
}
await run('send')
socket.onopen()
pagehide()
socket.frame({op:'ready'})
assert.equal(socket.messages.length,1)
assert.deepEqual(outcomes.pop(),{epoch,status:'suspended'})
assert.equal(outcomes.length,0)
console.log('GM wizard socket handshake, uncertain results and page suspension passed')

// A read never forwards raw item data, sends a draft or survives invalidation.
await run('open')
await run('world-start',{relay:'https://relay.example/another'})
assert.deepEqual(outcomes.pop(),{epoch,status:'expired'})
await run('world-start')
assert.equal(socket.url,'wss://relay.example/v2/browser-choices')
socket.onopen()
socket.frame({op:'ready'})
assert.deepEqual(socket.messages,[{world,token},{op:'list'}])
const choices=[{name:'Glow',pf2eKind:'actions'}]
socket.frame({op:'choices',choices:[{...choices[0],uuid:'private',secret:'private'}],truncated:false})
assert.deepEqual(outcomes.pop(),{epoch,status:'choices',choices,truncated:false})
const reader=socket
await run('send')
assert.equal(socket,reader)
socket.frame({op:'invalidate'})
assert.ok(reader.closed)
assert.deepEqual(outcomes.pop(),{epoch,status:'expired'})
await run('world-start')
reader.frame({op:'choices',choices})
assert.equal(outcomes.length,0)
await run('world-stop')
assert.ok(socket.closed)
await run('world-start')
pagehide()
assert.ok(socket.closed)
assert.deepEqual(outcomes.pop(),{epoch,status:'suspended'})
console.log('Single-use GM component reader and revocation passed')

// A paired relay accepts one scoped proof. Send the exact bytes signed by PWQ,
// including their original key ordering, and never replay on ambiguous close.
await run('open')
await run('send',{draft:{kind:'item',game_notices:{test:'example'}}})
socket.onopen()
socket.frame({op:'ready',features:['strike_range']})
assert.equal(socket.messages.length,1)
assert.equal(outcomes.pop().status,'unsupported_notices')
assert.ok(socket.closed)
await run('send',{draft:{kind:'monster',template_origin:{name:'Guardian',text:[]}}})
socket.onopen()
socket.frame({op:'ready',features:['wizard_rule_profiles']})
assert.equal(socket.messages.length,1)
assert.equal(outcomes.pop().status,'unsupported_template')
assert.ok(socket.closed)
await run('send',{requiresRuleProfiles:true})
socket.onopen()
socket.frame({op:'ready',features:['strike_range']})
assert.equal(socket.messages.length,1)
assert.equal(outcomes.pop().status,'unsupported_profiles')
assert.ok(socket.closed)
await run('send',{requiresRuleProfiles:true})
socket.onopen()
socket.frame({op:'ready',features:['wizard_rule_profiles']})
assert.equal(socket.messages.length,2)
socket.onclose()
assert.equal(outcomes.pop().status,'failed')
const ranged={name:'Scout',kind:'monster',attacks:[{name:'Bow',range_increment:60}]}
const wire=JSON.stringify({op:'wizard',draft:ranged})
const ticket={nonce:'a'.repeat(32),digest:'b'.repeat(64),proof:'c'.repeat(64),expires:1919191919,world}
const approval={wire,ticket}
const paired=()=>run('send',{token:undefined,draft:ranged,approval})
for(const features of [undefined,['strike_range']]) {
    await paired()
    socket.onopen()
    socket.frame({op:'ready',features})
    assert.deepEqual(socket.messages,[ticket])
    assert.equal(outcomes.pop().status,'unavailable')
    assert.ok(socket.closed)
}
await paired()
socket.onopen()
assert.deepEqual(socket.messages,[ticket])
socket.frame({op:'ready',features:['wizard_grant']})
assert.equal(socket.messages.length,1)
assert.equal(outcomes.pop().status,'unsupported_range')
assert.ok(socket.closed)
await paired()
socket.onopen()
socket.frame({op:'ready',features:['wizard_grant','strike_range']})
assert.deepEqual(socket.messages,[ticket,{op:'wizard',draft:ranged}])
socket.frame({op:'result',status:'created'})
assert.deepEqual(outcomes.pop(),{epoch,status:'created'})
for(const features of [undefined,[],['encounter_set']]) {
    await run('send',{draft:{kind:'encounter',name:'Beacon'}})
    socket.onopen()
    socket.frame({op:'ready',features})
    if(features?.length===0) {
        assert.equal(socket.messages.length,1)
        assert.equal(outcomes.pop().status,'unsupported_encounter')
    } else {
        socket.frame({op:'result',status:'created'})
        assert.equal(outcomes.pop().status,features?'created':'created_legacy')
    }
}
console.log('Scoped GM approvals, legacy receipts and range capability checks passed')
globalThis.location=new URL('https://pwq.example')
const art={url:'https://pwq.example/api/v1/wizard/artwork/'+'a'.repeat(64),sha256:'b'.repeat(64)}
const sendArt=artwork=>{
    const illustrated={...draft,artwork}
    return run('send',{token:undefined,draft:illustrated,approval:{ticket,wire:JSON.stringify({op:'wizard',draft:illustrated})}})
}
const beforeArt=requests
await run('send',{draft:{...draft,artwork:art}})
assert.equal(outcomes.pop().status,'unavailable')
await sendArt({...art,url:art.url.replace('pwq.example','other.example')})
assert.equal(outcomes.pop().status,'unavailable')
assert.equal(requests,beforeArt)
await sendArt(art)
socket.onopen()
socket.frame({op:'ready',features:['wizard_grant']})
assert.deepEqual(socket.messages,[ticket])
assert.equal(outcomes.pop().status,'unsupported_artwork')
await sendArt(art)
socket.onopen()
socket.frame({op:'ready',features:['wizard_grant','wizard_artwork']})
assert.deepEqual(socket.messages,[ticket,{op:'wizard',draft:{...draft,artwork:art}}])
socket.frame({op:'result',status:'created'})
assert.deepEqual(outcomes.pop(),{epoch,status:'created'})

// Catalogue reads are isolated from both publication and player library access.
globalThis.removeEventListener=()=>{}
const destination={world,relay_url:'https://relay.example'}
const query={op:'search',q:'Beacon'}
const grant={relay_url:destination.relay_url,ticket:{world,proof:token},wire:JSON.stringify(query)}
const read=(overrides={},active=()=>true,signal=new AbortController().signal)=>
    catalogueRead({destination},{...grant,...overrides},active,signal)
// Persistent settings need no pairing code or timer. Preserve a deadline only
// when the older module explicitly includes one.
for(const result of [{lease:'a'.repeat(36),count:0},{lease:'b'.repeat(36),count:3},
        {lease:'c'.repeat(36),count:2,until:Date.now()+60000}]){
    const opened=read({wire:JSON.stringify({op:'open'})})
    socket.onopen()
    assert.deepEqual(socket.messages,[grant.ticket,{op:'open'}])
    socket.frame(result)
    assert.deepEqual(await opened,result)
    assert.ok(socket.closed)
}
const beforeRead=requests
await assert.rejects(read({relay_url:'https://another.example'}))
await assert.rejects(read({ticket:{world:'elsewhere',proof:token}}))
await assert.rejects(read({},()=>false))
assert.equal(requests,beforeRead)
const pending=read()
assert.equal(socket.url,'wss://relay.example/v2/browser-catalogue')
socket.onopen()
assert.deepEqual(socket.messages,[grant.ticket,query])
socket.frame({templates:[]})
assert.deepEqual(await pending,{templates:[]})
assert.ok(socket.closed)
let authorised=true
const stale=read({},()=>authorised)
socket.onopen()
authorised=false
socket.frame({templates:[{title:'Discard me'}]})
assert.deepEqual(await stale,{unavailable:true})
const cancel=new AbortController()
const cancelled=read({},()=>true,cancel.signal)
cancel.abort()
assert.deepEqual(await cancelled,{unavailable:true})
assert.ok(socket.closed)
assert.deepEqual(socket.messages,[])
console.log('Catalogue destination checks, one-shot reads, revocation and cancellation passed')
