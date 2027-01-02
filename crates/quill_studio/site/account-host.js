// Browser-only primitives. Routing, review and authorization state live in Rust.
const base = globalThis.document?.body?.dataset?.base || ''
const invite = 'pwq.invite'+base, proof = 'pwq.browser-proof'+base, resume='pwq.return'+base
export function accountBoot() {
    const fragment = location.hash
    const signin = fragment.startsWith('#signin=') ? fragment.slice(8) : ''
    if (fragment.startsWith('#invite=') || signin) {
        history.replaceState(history.state,'',location.pathname)
        if (!signin) {
            const code = fragment.slice(8)
            if (/^[0-9a-f]{64}$/.test(code)) sessionStorage.setItem(invite,code)
            else sessionStorage.removeItem(invite)
        }
    }
    const verifier = signin && sessionStorage.getItem(proof)
    const returnRoute=verifier && sessionStorage.getItem(resume)
    if (signin) {
        sessionStorage.removeItem(proof)
        sessionStorage.removeItem(resume)
    }
    return {returnPlan:fragment==="#plan",mic:fragment.startsWith('#mic=')?fragment.slice(5):null,signin,verifier,returnRoute,invite:sessionStorage.getItem(invite),account:fragment==='#account',
        qr:!!sessionStorage.getItem('pwq.qr'+base),secure:!!crypto.subtle}
}

// Cloud service lives beside the standard API. Expose only two POST routes
// under this deployment. Never forward a login credential across a redirect.
function billingUrl(value) {
    const url=new URL(value)
    if(url.username || url.password || !['https://billing.stripe.com','https://checkout.stripe.com'].includes(url.origin)
        || url.protocol!=='https:')throw Error('Invalid checkout destination')
    return url.href
}
export async function billingRequest({id,method,path},token,deliver) {
    const secret=token()
    let result={id,status:0}
    try {
        if(!secret || method!=='POST'|| !/^\/(?:portal|checkout\/[a-zA-Z][a-zA-Z0-9_-]{0,31})$/.test(path))throw Error()
        const url=new URL(base+'/cloud'+path,location.origin)
        if(url.origin!==location.origin || url.pathname!==base+'/cloud'+path || url.search || url.hash)throw Error()
        const response=await fetch(url,{method,headers:{Authorization:'Bearer '+secret},
            cache:'no-store',mode:'same-origin',redirect:'error',credentials:'omit',signal:AbortSignal.timeout(20000)})
        // Rust only resumes navigation for the original, still active view.
        if(response.ok)result={id,status:200,data:{url:billingUrl((await response.json()).url)}}
        else result={id,status:response.status}
    } catch { /* Suppress opaque Stripe responses and errors. */ }
    if(secret===token())deliver('response',JSON.stringify(result))
}

export async function accountEffect(effect,send) {
    switch(effect.kind) {
        case 'a:connect':
            connect(send)
            if(effect.find)find()
            break
        case 'a:ready':
            ready=true
            tabs?.postMessage('ready')
            break
        case 'a:find':
            find()
            break
        case 'a:respond':
            channels.get(effect.id)?.postMessage(effect.message)
            if(effect.done)release(effect.id)
            break
        case 'a:send': {
            const finish = result => {
                clearTimeout(timeout)
                peer.onmessage=null
                send('a:result',JSON.stringify(result))
            }
            timeout=setTimeout(()=>finish({status:408}),10000)
            peer.onmessage=({data})=>finish(data)
            peer.postMessage(effect.message)
            break
        }
        case 'a:invite':
            if (effect.code) sessionStorage.setItem(invite,effect.code)
            else sessionStorage.removeItem(invite)
            break
        case 'a:qr-flag':
            if (effect.qr) sessionStorage.setItem('pwq.qr'+base,'1')
            else sessionStorage.removeItem('pwq.qr'+base)
            break
        case 'a:proof': {
            const encode = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll('+','-').replaceAll('/','_').replaceAll('=','')
            const verifier = encode(crypto.getRandomValues(new Uint8Array(32)))
            const challenge = encode(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier)))
            send('a:proof',JSON.stringify({verifier,challenge,attempt:effect.attempt}))
            break
        }
        case 'a:plan-redirect':
            location.assign(billingUrl(effect.url))
            break
        case 'a:redirect': {
            const url = new URL(effect.url,location.origin)
            if (url.protocol !== 'https:' && url.origin !== location.origin) throw Error('Invalid sign-in location.')
            if (effect.verifier) {
                sessionStorage.setItem(proof,effect.verifier)
                sessionStorage.setItem(resume,history.state?.route || location.pathname.slice(base.length+1))
            }
            location.assign(url.href)
            break
        }
        case 'a:qr': {
            const {width,pixels,id} = effect
            if (!Number.isInteger(width)||width<1||width>177||pixels.length!==width*width) throw Error('Invalid sign-in image.')
            const canvas = new OffscreenCanvas((width+8)*6,(width+8)*6)
            const ctx = canvas.getContext('2d')
            ctx.fillStyle='#fff'
            ctx.fillRect(0,0,canvas.width,canvas.height)
            ctx.fillStyle='#000'
            for(let i=0;i<pixels.length;i++)if(pixels[i]==='1')ctx.fillRect((i%width+4)*6,(Math.floor(i/width)+4)*6,6,6)
            const image = new FileReader()
            image.onload = () => send('a:image:'+id,image.result)
            image.readAsDataURL(await canvas.convertToBlob())
            break
        }
        case 'a:poll':
            setTimeout(()=>send('a:poll',effect.id),2000)
            break
        case 'a:wizard-open':
            stopWizard()
            wizard={epoch:effect.epoch,send}
            break
        case 'a:wizard-world-start':
            return worldChoices(effect)
        case 'a:wizard-world-stop':
            if(wizard?.epoch===effect.epoch)stopChoices()
            break
        case 'a:wizard-send':
            return sendWizard(effect)
        case 'a:wizard-stop':
            return stopWizard()
        case 'a:relay-check':
            return readSetupCheck(effect,send)
        case 'a:relay-copy':
            return copyRelaySetup(effect,send)
        case 'a:relay-start':
            return connectRelay(effect,send,1)
        case 'a:relay-record':
            if(setup?.epoch===effect.epoch)setup.record=effect.enabled===true
            break
        case 'a:relay-align':
            if(setup?.epoch===effect.epoch && Number.isFinite(setup.start))
                notifyRelay(send,effect.epoch,'align',{roundtrip_ms:Math.round(performance.now()-setup.start)})
            break
        case 'a:relay-download': {
            const anchor=document.createElement('a')
            anchor.href=URL.createObjectURL(new Blob([JSON.stringify(effect.data)],{type:'application/json'}))
            anchor.download='PWQ-public-rolls.json'
            try { anchor.click() } finally { setTimeout(()=>URL.revokeObjectURL(anchor.href),30000) }
            break
        }
        case 'a:relay-library':
            return connectRelay(effect,send,2)
        case 'a:relay-refresh': {
            const reader=readers.get(2)
            if(reader?.ready && setup?.epoch===effect.epoch && !reader.refresh){
                reader.refresh=setTimeout(()=>{
                    reader.refresh=undefined
                    if(readers.get(2)===reader)notifyRelay(send,effect.epoch,'library-refresh')
                },350)
            }
            break
        }
        case 'a:relay-request':
            return requestDocument(effect,send)
        case 'a:relay-stop':
            return stopRelay()
        case 'a:copy':
            await navigator.clipboard.writeText(effect.value)
            send('a:copied','')
            break
    }
}

// Transfer only message ports through the shared worker. Requests and
// replies travel directly between the two tabs over the resulting channel.
const channels=new Map()
let tabs,peer,ready=false,nextId=0,lookup=0,timeout
function release(id){
    channels.get(id)?.close()
    channels.delete(id)
}
function connect(send){
    addEventListener('hashchange',()=>{
        if(location.hash.startsWith('#invite=')){
            const code=location.hash.slice(8)
            history.replaceState(history.state,'',location.pathname)
            send('a:fragment',code)
        }
    })
    try { tabs=new SharedWorker(base+'/invitation-tabs.js').port } catch { return }
    tabs.onmessage=({ports:[channel]})=>{
        channel.postMessage(ready)
        if(!ready)return channel.close()
        const id=++nextId
        channels.set(id,channel)
        channel.onmessage=({data})=>send('a:channel',JSON.stringify({action:data.action,invitation:data.invitation,id}))
        setTimeout(()=>{
            if(!channels.has(id))return
            release(id)
            send('a:drop',String(id))
        },300000)
    }
    addEventListener('pagehide',()=>tabs.postMessage('leave'))
    addEventListener('pageshow',()=>{if(ready)tabs.postMessage('ready')})
    function findPeer(){
        const key=++lookup
        clearTimeout(timeout)
        peer?.close()
        const {port1,port2}=new MessageChannel()
        port1.onmessage=({ports:[port]})=>{
            port1.close()
            if(!port||key!==lookup)return port?.close()
            peer=port
            send('a:found','')
        }
        tabs.postMessage('find',[port2])
    }
    find=findPeer
}
let find=()=>{}

// Keys live in this tab only while the player's relay panel is open. Never
// send a registration token via a URL, PWQ request, event callback or storage.
let setup
const readers=new Map()
function stopRelay() {
    setup=undefined
    const previous=Array.from(readers.values())
    readers.clear()
    for(const reader of previous) {
        clearTimeout(reader.timer)
        clearTimeout(reader.refresh)
        reader.socket.close()
    }
}
globalThis.addEventListener?.('pagehide',()=>{
    // A page can be frozen and later restored with its WASM model intact.
    const pending=wizard
    stopWizard()
    if(pending)pending.send('a:wizard-status',JSON.stringify({epoch:pending.epoch,status:'suspended'}))
    const closePanel=setup?.closePanel
    stopRelay()
    closePanel?.()
})
function notifyRelay(send,epoch,state,fields={}) {
    send('a:relay-notify',JSON.stringify({epoch,state,...fields}))
}
// Read only on the user's explicit click. Never forward clipboard text, identifiers,
// credentials or arbitrary fields to WASM. This is diagnostic, never authority.
async function readSetupCheck({epoch,request,relay,world,origin},send) {
    let result={request,valid:false}
    try {
        const raw=await navigator.clipboard.readText()
        if(raw.length>2048 || !raw.startsWith('PWQ-CHECK ')) throw Error()
        const d=JSON.parse(raw.slice(10))
        if(!Number.isSafeInteger(d.time) || Math.abs(Date.now()-d.time)>300000 ||
            typeof d.version!=='string' || !/^\d{1,5}\.\d{1,5}\.\d{1,5}$/.test(d.version) ||
            !Number.isSafeInteger(d.protocol) || !Number.isSafeInteger(d.generation) ||
            !['gm','player'].includes(d.role) || typeof d.library!=='boolean') throw Error()
        result={request,valid:true,version:d.version,generation:d.generation,protocol:d.protocol,
            origin:origin ? d.origin===origin : null,relay:d.relay===relay,world:d.world===world,
            gm:d.role==='gm',library:d.library}
    } catch { /* Clipboard unavailable, expired or unrelated. */ }
    notifyRelay(send,epoch,'setup-check',result)
}
async function copyRelaySetup({epoch,relay,world},send) {
    stopRelay()
    try {
        const endpoint=new URL(relay)
        if(endpoint.protocol!=='https:' || endpoint.origin!==relay || !world) throw Error()
        const token=Array.from(crypto.getRandomValues(new Uint8Array(32)),v=>v.toString(16).padStart(2,'0')).join('')
        const current={epoch,relay,world,token,closePanel:()=>notifyRelay(send,epoch,'suspended')}
        setup=current
        await navigator.clipboard.writeText(JSON.stringify({pwq:1,relay,world,token}))
        if(setup===current)notifyRelay(send,epoch,'paired')
    } catch {
        if(setup?.epoch===epoch)stopRelay()
        notifyRelay(send,epoch,'error')
    }
}
function requestDocument({epoch,request},send) {
    const reader=readers.get(2)
    if(!reader?.ready || setup?.epoch!==epoch)return notifyRelay(send,epoch,'library-closed')
    // Negotiate on the first list request only. Legacy relays require an
    // exact {world,token} handshake and continue receiving legacy commands.
    if(reader.directory && request.op==='list' && request.cursor===undefined){
        request={op:'list',cursor:1}
        reader.directory=false
    }
    try { reader.socket.send(JSON.stringify(request)) } catch { reader.end() }
}
function connectRelay({epoch,relay,world},send,protocol) {
    const key=setup, library=protocol===2
    const closed=()=>notifyRelay(send,epoch,library?'library-closed':'closed')
    if(!key || key.epoch!==epoch || key.relay!==relay || key.world!==world || readers.has(protocol))return closed()
    let socket
    try { socket=new WebSocket('wss://'+relay.slice(8)+(library?'/v2/browser-library':'/v1/browser-events')) }
    catch { return closed() }
    function end() {
        if(readers.get(protocol)!==reader)return
        clearTimeout(reader.timer)
        clearTimeout(reader.refresh)
        readers.delete(protocol)
        if(!library)key.record=false
        socket.close()
        closed()
    }
    const reader={socket,timer:setTimeout(end,10000),ready:false,end}
    readers.set(protocol,reader)
    socket.onclose=socket.onerror=end
    socket.onopen=()=>{
        if(readers.get(protocol)===reader && setup===key)
            socket.send(JSON.stringify({world,token:key.token}))
    }
    socket.onmessage=({data})=>{
        if(readers.get(protocol)!==reader || setup!==key)return
        if(typeof data!=='string' || data.length>(library?4194304:16384))return end()
        let frame
        try { frame=JSON.parse(data) } catch { return end() }
        if(!reader.ready) {
            if(frame?.ready!==true || frame.protocol!==protocol)return end()
            reader.directory=library && frame.directory===1
            reader.ready=true
            clearTimeout(reader.timer)
            if(!library) key.start ??= performance.now()
            notifyRelay(send,epoch,library?'library-ready':'connected')
            return
        }
        if(library) {
            notifyRelay(send,epoch,'library',{data:frame})
        } else if(typeof frame?.user==='string' && typeof frame.text==='string') {
            const offset_ms=Math.max(0,Math.round(performance.now()-key.start))
            notifyRelay(send,epoch,'event',{user:frame.user,text:frame.text,offset_ms,
                event_kind:frame.kind,total:frame.total,d20:frame.d20,
                event_id:key.record && typeof frame.id==='string'?frame.id:undefined})
        }
    }
}

// Separate GM library token and short-lived connection. A missing receipt is
// uncertain, even when the WebSocket closes cleanly. Never replay the draft.
let wizard
// This GM reader may only list PF2e component names. Keep the socket alive
// through the pick so revocation, invalidation and timeouts clear the names.
function stopChoices() {
    const reader=wizard?.reader
    if(!reader)return
    wizard.reader=undefined
    clearTimeout(reader.timer)
    reader.socket?.close()
}
function worldChoices({epoch,relay,world,token}) {
    const current=wizard
    if(!current || current.epoch!==epoch || current.socket || current.reader)return
    const reader=current.reader={}
    const active=()=>wizard===current && current.reader===reader
    const expire=()=>{
        if(!active())return
        stopChoices()
        current.send('a:wizard-status',JSON.stringify({epoch,status:'expired'}))
    }
    try {
        const origin=new URL(relay)
        if(origin.protocol!=='https:' || origin.origin!==relay || !world ||
           !/^[a-f0-9]{64}$/.test(token))return expire()
        const socket=reader.socket=new WebSocket('wss://'+relay.slice(8)+'/v2/browser-choices')
        reader.timer=setTimeout(expire,10000)
        socket.onclose=socket.onerror=expire
        socket.onopen=()=>{
            if(!active())return
            try {socket.send(JSON.stringify({world,token}))} catch {expire()}
            finally {token=''}
        }
        socket.onmessage=({data})=>{
            if(!active())return
            if(typeof data!=='string' || data.length>2097152)return expire()
            try {
                const frame=JSON.parse(data)
                if(!reader.requested && frame.op==='ready'){
                    reader.requested=true
                    socket.send(JSON.stringify({op:'list'}))
                    return
                }
                if(!reader.requested || reader.loaded || frame.op!=='choices' ||
                   !Array.isArray(frame.choices) || frame.choices.length>2048)return expire()
                reader.loaded=true
                clearTimeout(reader.timer)
                reader.timer=setTimeout(expire,50000)
                const choices=frame.choices.map(({name,pf2eKind})=>{
                    if(typeof name!=='string' || typeof pf2eKind!=='string')throw Error()
                    return {name,pf2eKind}
                })
                current.send('a:wizard-status',JSON.stringify({epoch,status:'choices',choices,truncated:frame.truncated===true}))
            } catch {expire()}
        }
    } catch {expire()}
}
function stopWizard() {
    stopChoices()
    const old=wizard
    wizard=undefined
    clearTimeout(old?.timeout)
    old?.socket?.close()
}
function sendWizard({epoch,relay,world,token,draft,approval,requiresRuleProfiles}) {
    const current=wizard
    if(!current || current.epoch!==epoch || current.socket || current.reader)return
    let submitted=false,legacyEncounter=false
    function finish(status) {
        if(wizard!==current)return
        stopWizard()
        wizard={epoch,send:current.send}
        current.send('a:wizard-status',JSON.stringify({epoch,status}))
    }
    const failed=()=>finish(submitted?'failed':'unavailable')
    try {
        const origin=new URL(relay)
        if(origin.protocol!=='https:' || origin.origin!==relay || !world)return failed()
        if(draft.artwork) {
            if(!approval || !/^[a-f0-9]{64}$/.test(draft.artwork.sha256))return failed()
            const prefix=location.origin+base+'/api/v1/wizard/artwork/'
            const url=draft.artwork.url
            if(location.protocol!=='https:' || typeof url!=='string' || !url.startsWith(prefix) ||
                !/^[a-f0-9]{64}$/.test(url.slice(prefix.length)))return failed()
        }
        let auth
        if(approval) {
            const ticket=approval.ticket
            if(token || ticket.world!==world || !Number.isSafeInteger(ticket.expires) ||
                !/^[a-f0-9]{32}$/.test(ticket.nonce) || !/^[a-f0-9]{64}$/.test(ticket.proof) ||
                !/^[a-f0-9]{64}$/.test(ticket.digest) || typeof approval.wire!=='string')return failed()
            const {nonce,expires,digest,proof}=ticket
            auth={world,nonce,expires,digest,proof}
        } else {
            if(!/^[a-f0-9]{64}$/.test(token))return failed()
            auth={world,token}
        }
        const ws=current.socket=new WebSocket('wss://'+relay.slice(8)+'/v2/browser-wizard')
        current.timeout=setTimeout(failed,10000)
        ws.onclose=ws.onerror=failed
        ws.onopen=()=>{
            if(wizard!==current)return
            try {ws.send(JSON.stringify(auth))} catch { failed() }
            finally {auth=undefined;token=''}
        }
        ws.onmessage=({data})=>{
            if(wizard!==current)return
            if(typeof data!=='string' || data.length>4096)return failed()
            try {
                const message=JSON.parse(data)
                if(!submitted && message.op==='ready') {
                    const features=Array.isArray(message.features)?message.features:null
                    if(approval && !features?.includes('wizard_grant'))return failed()
                    if(draft.template_origin && !features?.includes('wizard_template_origin'))return finish('unsupported_template')
                    if(requiresRuleProfiles && !features?.includes('wizard_rule_profiles'))return finish('unsupported_profiles')
                    if(draft.game_notices && !features?.includes('wizard_notices'))return finish('unsupported_notices')
                    if(draft.artwork && !features?.includes('wizard_artwork'))return finish('unsupported_artwork')
                    if([draft,...(draft.attacks||[])].some(a=>a.range_increment!=null || a.range_max!=null)
                        && !features?.includes('strike_range'))return finish('unsupported_range')
                    if(draft.kind==='encounter' && features && !features.includes('encounter_set'))return finish('unsupported_encounter')
                    legacyEncounter=draft.kind==='encounter' && !features
                    submitted=true
                    clearTimeout(current.timeout)
                    current.timeout=setTimeout(failed,125000)
                    ws.send(approval?.wire??JSON.stringify({op:'wizard',draft}))
                } else if(submitted && message.op==='result' &&
                    ['created','reused','rejected','conflict','partial','failed'].includes(message.status)){
                    finish(legacyEncounter && message.status==='created'?'created_legacy':message.status)
                } else failed()
            } catch { failed() }
        }
    } catch {failed()}
}

// A one-shot read never gets the account token or a reusable library key.
export async function catalogueRead(body,grant,active,signal) {
    const {relay_url:relay,ticket,wire}=grant
    if (signal.aborted || !active() || relay!==body.destination.relay_url || new URL(relay).origin!==relay ||
        !relay.startsWith('https://') || ticket.world!==body.destination.world ||
        !/^[a-f0-9]{64}$/.test(ticket.proof) || typeof wire!=='string' || wire.length>2048) throw Error()
    return new Promise(resolve=>{
        const ws=new WebSocket('wss://'+relay.slice(8)+'/v2/browser-catalogue')
        const stop=()=>finish({unavailable:true})
        signal.addEventListener('abort',stop)
        const timer=setTimeout(stop,95000)
        function finish(data) {
            signal.removeEventListener('abort',stop)
            clearTimeout(timer)
            removeEventListener('pagehide',stop)
            ws.onmessage=ws.onerror=ws.onclose=ws.onopen=null
            ws.close()
            resolve(data)
        }
        addEventListener('pagehide',stop)
        ws.onerror=ws.onclose=stop
        ws.onopen=()=>{
            if(!active())return stop()
            ws.send(JSON.stringify(ticket))
            ws.send(wire)
        }
        ws.onmessage=({data})=>{
            if(!active() || typeof data!=='string' || data.length>131072)return stop()
            try {finish(JSON.parse(data))} catch {stop()}
        }
    })
}
