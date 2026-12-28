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
    return {mic:fragment.startsWith('#mic=')?fragment.slice(5):null,signin,verifier,returnRoute,invite:sessionStorage.getItem(invite),account:fragment==='#account',
        qr:!!sessionStorage.getItem('pwq.qr'+base),secure:!!crypto.subtle}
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
        case 'a:relay-copy':
            return copyRelaySetup(effect,send)
        case 'a:relay-start':
            return connectRelay(effect,send)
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
let setup,listener
function stopRelay() {
    setup=undefined
    const previous=listener
    listener=undefined
    if (previous) {
        clearTimeout(previous.timer)
        previous.socket.close()
    }
}
globalThis.addEventListener?.('pagehide',stopRelay)
function notifyRelay(send,epoch,state,fields={}) {
    send('a:relay-notify',JSON.stringify({epoch,state,...fields}))
}
async function copyRelaySetup({epoch,relay,world},send) {
    stopRelay()
    try {
        const endpoint=new URL(relay)
        if(endpoint.protocol!=='https:' || endpoint.origin!==relay || !world) throw Error()
        const token=Array.from(crypto.getRandomValues(new Uint8Array(32)),v=>v.toString(16).padStart(2,'0')).join('')
        const current={epoch,relay,world,token}
        setup=current
        await navigator.clipboard.writeText(JSON.stringify({pwq:1,relay,world,token}))
        if(setup===current)notifyRelay(send,epoch,'paired')
    } catch {
        if(setup?.epoch===epoch)stopRelay()
        notifyRelay(send,epoch,'error')
    }
}
function connectRelay({epoch,relay,world},send) {
    const key=setup
    const closed=()=>notifyRelay(send,epoch,'closed')
    if(!key || key.epoch!==epoch || key.relay!==relay || key.world!==world || listener)return closed()
    let socket
    try { socket=new WebSocket('wss://'+relay.slice(8)+'/v1/browser-events') }
    catch { return closed() }
    let ready=false
    function end() {
        if(listener?.socket!==socket)return
        clearTimeout(listener.timer)
        listener=undefined
        socket.close()
        closed()
    }
    listener={socket,timer:setTimeout(end,10000)}
    socket.onclose=socket.onerror=end
    socket.onopen=()=>{
        if(listener?.socket===socket && setup===key)
            socket.send(JSON.stringify({world,token:key.token}))
    }
    socket.onmessage=({data})=>{
        if(listener?.socket!==socket || setup!==key)return
        if(typeof data!=='string' || data.length>16384)return end()
        let frame
        try { frame=JSON.parse(data) } catch { return end() }
        if(!ready) {
            if(frame?.ready!==true || frame.protocol!==1)return end()
            ready=true
            clearTimeout(listener.timer)
            notifyRelay(send,epoch,'connected')
            return
        }
        if(typeof frame?.user==='string' && typeof frame.text==='string')
            notifyRelay(send,epoch,'event',{user:frame.user,text:frame.text})
    }
}
