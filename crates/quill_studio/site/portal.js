// Thin browser host. Rust owns the authorised controls and application state.
// Only platform capabilities, I/O effects and their results cross this boundary.
import init, {launch_portal, portal_event, portal_input, portal_tick, portal_resize_navigation} from './quill_studio.js'

import * as portal from './quill_studio.js'
import {mountNavigation} from './drawable.js'

performance.mark('pwq-loader')
const hybrid=document.body.hasAttribute('data-hybrid')
document.body.classList.toggle('hybrid',hybrid)
let graph, pendingGraph
function clearGraph(){
    pendingGraph?.disconnect()
    pendingGraph=undefined
    graph?.clear()
    document.body.classList.remove('graph-fallback')
}
function presentGraph(root){
    const element=root.querySelector('.constellation')
    if(!element || root.querySelector('[role=dialog]'))return
    // Small viewports use the accessible list, including after a resize.
    const width=element.classList.contains('exploring') ? 0 : parseFloat(getComputedStyle(element).getPropertyValue('--pwq-graph-min'))
    if(element.getBoundingClientRect().width<width && typeof ResizeObserver==='function'){
        pendingGraph=new ResizeObserver(()=>{
            if(element.isConnected && element.getBoundingClientRect().width>=width){
                pendingGraph.disconnect()
                presentGraph(root)
            }
        })
        pendingGraph.observe(element)
        return
    }
    Promise.all([import('./graph-svg.js'),import('./graph-pan.js')]).then(([svg,pan])=>{
        if(!element.isConnected)return
        graph=svg
        pan.bindViewport(element)
        svg.show(element,width)
    }).catch(()=>{
        if(element.isConnected)document.body.classList.add('graph-fallback')
    })
}
const demo = document.body.dataset.demo === 'true'
const base = document.body.dataset.base || ''
const page = route => base+'/'+(route==='home'?'campaigns':route==='transcript'?'sessions':route)
const initial = location.pathname.slice(base.length+1).replace(/\/$/,'')
const routeToken = path => path==='sessions'?'transcript':path==='campaigns'?'home':path
const graphKey='pwq.graph.v1'+base
const selectionKey='pwq.selection'+base
const loading = document.getElementById('pwq-loading')
const fallback = new URL(location.pathname,location.origin)
fallback.searchParams.set('classic','1')
loading.querySelector('a').href = fallback.href
const failure = globalThis.pwqFailure = () => {
    loading.hidden = false
    loading.firstChild.textContent = 'Unable to display this view. '
}
const now = globalThis.pwqNow = () => new Date().toISOString()
const demoKey = 'pwq.lantern-demo.v1'+(base==='/demo'?'':base)
const token = () => demo ? null : sessionStorage.getItem('pwq.token'+base)
const slot = () => Math.floor(Date.now()/1800000)
const period = slot()
function clock(){
    const remaining = Math.ceil(((period+1)*1800000-Date.now())/1000)
    return [Math.floor(remaining/60),remaining%60].map(n=>String(n).padStart(2,'0')).join(':')
}
let epoch = 0, socket, timer
function send(action,value='') {
    if(demo && period!==slot()){ location.reload(); return }
    try { portal_event(action,value) } catch { failure() }
}
// One cancellable, visible-only timer. Only Rust decides what can be read.
let refreshTimer, refreshPending = false
function refreshTick() {
    clearTimeout(refreshTimer)
    if (!document.hidden && navigator.onLine && refreshPending && token()) {
        refreshPending = false
        send('refresh-tick')
    }
}
function refreshAfter(ms) {
    clearTimeout(refreshTimer)
    refreshPending = !!ms
    if (ms && !document.hidden && navigator.onLine) refreshTimer = setTimeout(refreshTick, ms)
}
function watch(path) {
    clearTimeout(timer)
    socket?.close()
    socket = null
    if (!path || !token()) return
    const ws = socket = new WebSocket((location.protocol==='https:'?'wss:':'ws:')+'//'+location.host+base+'/api/v1/events')
    ws.onopen=()=>{if(ws===socket)ws.send(JSON.stringify({token:token(),wid:path.split('/').pop()}))}
    ws.onmessage=()=>{
        if(ws!==socket)return
        clearTimeout(timer)
        timer=setTimeout(()=>send('watch'),200)
    }
    ws.onclose=()=>{
        if(ws!==socket)return
        clearTimeout(timer)
        timer=setTimeout(()=>{if(ws===socket)watch(path)},3000)
        send('watch')
    }
}
function base64(blob) {
    return new Promise((resolve,reject)=>{
        const reader = new FileReader()
        reader.onload=()=>resolve(reader.result.split(',')[1])
        reader.onerror=()=>reject(reader.error)
        reader.readAsDataURL(blob)
    })
}
let artPicker
addEventListener('pagehide',()=>artPicker?.cancel())
function chooseArtwork(){
    artPicker?.cancel()
    return new Promise(resolve=>{
        const input=document.createElement('input')
        input.type='file'
        input.accept='image/png'
        const handle=artPicker={cancel:()=>finish(null)}
        function finish(file){
            if(artPicker!==handle)return
            artPicker=undefined
            resolve(file)
        }
        input.onchange=()=>finish(input.files?.[0])
        input.oncancel=handle.cancel
        input.click()
    })
}
// Transport only. The shared Rust wizard chooses the operation and validates
// the campaign again before projecting a reply.
let catalogueExpiry, cancelCatalogue, catalogueEpoch=0
async function catalogueRead(body,grant,active) {
    const {relay_url:relay,ticket,wire}=grant
    if (!active() || relay!==body.destination.relay_url || new URL(relay).origin!==relay ||
        !relay.startsWith('https://') || ticket.world!==body.destination.world ||
        !/^[a-f0-9]{64}$/.test(ticket.proof) || typeof wire!=='string' || wire.length>2048) throw Error()
    return new Promise(resolve=>{
        const ws=new WebSocket('wss://'+relay.slice(8)+'/v2/browser-catalogue')
        const stop=()=>finish({unavailable:true})
        cancelCatalogue=stop
        const timer=setTimeout(stop,95000)
        function finish(data) {
            if(cancelCatalogue===stop)cancelCatalogue=undefined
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
async function request({id,method,path,body,tag},deliver) {
    const secret=token(),epoch=catalogueEpoch
    const headers = new Headers()
    if (secret) headers.set('Authorization','Bearer '+secret)
    if (body!=null) headers.set('Content-Type','application/json')
    let result
    try {
        const url=new URL(base+'/api/v1'+path,location.origin)
        if(url.origin!==location.origin || !url.pathname.startsWith(base+'/api/v1/'))throw Error()
        let payload=body==null?undefined:JSON.stringify(body)
        if(tag==='a:wizard-art-pick'){
            if(!secret || method!=='PUT' || !Number.isSafeInteger(body.limit) || body.limit<=0 ||
                !/\/wizard\/[a-f0-9-]{36}\/artwork\?base=\d+$/.test(path))throw Error()
            const file=await chooseArtwork()
            if(token()!==secret)return
            if(!file || !file.size || file.size>body.limit || file.type!=='image/png'){
                deliver('response',JSON.stringify({id,status:422,error:file?'Choose a PNG within the displayed size limit.':'Upload cancelled.'}))
                return
            }
            payload=file
            headers.set('Content-Type','image/png')
        }
        const response=await fetch(url,{method,headers,body:payload,
            cache:'no-store',mode:'same-origin',redirect:'error',credentials:'same-origin',signal:AbortSignal.timeout(60000)})
        const type=response.headers.get('Content-Type')||''
        let data=response.status===204 ? null : type.startsWith('image/png') ? await base64(await response.blob()) :
            type.includes('json') ? await response.json() : await response.text()
        if(response.ok && method==='POST' && path.endsWith('/wizard/catalogue') && body.request.op!=='check'){
            try { data=await catalogueRead(body,data,()=>secret && token()===secret && epoch===catalogueEpoch) }
            catch {data={unavailable:true}}
            if(body.request.op==='open' && typeof data?.lease==='string' && data.lease.length===36){
                const lease=data.lease
                clearTimeout(catalogueExpiry)
                catalogueExpiry=setTimeout(()=>deliver('catalogue-expired',lease),300000)
            }
            if(body.request.op==='close')clearTimeout(catalogueExpiry)
        }
        if(tag?.startsWith('n:public:issue:')){
            const host=await import('./notebook-host.js')
            data=response.ok && secret===token() ? host.handoutReceipt(data) : null
        }
        result={id,status:response.status,data,expired:response.status===401 && !!secret,
            error:typeof data?.error==='string'?data.error:'Request failed ('+response.status+')'}
    } catch { result={id,status:0,error:'The server could not be reached. Try again.'} }
    if(secret===token())deliver('response',JSON.stringify(result))
}
function pickFile(e,deliver){
    const picker=document.createElement('input')
    picker.type='file'
    const importing=e.key==='c:import'
    picker.accept=importing?'.md,.markdown,.json':'image/png'
    picker.onchange=async()=>{
        const file=picker.files[0]
        if(!file)return
        if(importing){
            try {
                if(!file.size || file.size>2097152)throw Error()
                const text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer())
                deliver('file:'+e.id,JSON.stringify({name:file.name,text}))
            } catch { deliver('error','Choose a UTF-8 Markdown or JSON file up to 2 MiB.') }
            return
        }
        try {
            if (file.size>524288 || file.type!=='image/png')throw Error()
            const head=new DataView(await file.slice(0,24).arrayBuffer())
            if(head.getUint32(0)!==0x89504e47 || head.getUint32(4)!==0x0d0a1a0a ||
               head.getUint32(16)>2048 || head.getUint32(20)>2048)throw Error()
            deliver('file:'+e.id,await base64(file))
        } catch { deliver('error','Choose a PNG up to 2048 × 2048 pixels and 512 KiB.') }
    }
    picker.click()
}
const zoomKey=demo?'pwq.demo.textZoom':'pwq.textZoom'
const pauseKey='pwq.paused.'+base
// Keep edits out of local/sessionStorage and serialize operations per tab.
// The non-exportable key is structured-cloned alongside the ciphertext.
// Same-origin scripts remain trusted. Rust checks grants before every read.
let draftQueue=Promise.resolve()
function draftStore(){
    return new Promise((resolve,reject)=>{
        const operation=indexedDB.open('pwq.drafts.'+base,1)
        operation.onupgradeneeded=()=>operation.result.createObjectStore('changes')
        operation.onsuccess=()=>resolve(operation.result)
        operation.onerror=()=>reject(operation.error)
    })
}
async function draftIO(e){
    const aad=new TextEncoder().encode(JSON.stringify([base,...e.scope]))
    let record
    if(e.op==='write' && e.data){
        const key=await crypto.subtle.generateKey({name:'AES-GCM',length:256},false,['encrypt','decrypt'])
        const iv=crypto.getRandomValues(new Uint8Array(12))
        const cipher=await crypto.subtle.encrypt({name:'AES-GCM',iv,additionalData:aad},key,new TextEncoder().encode(JSON.stringify(e.data)))
        record={key,iv,cipher,stamp:e.data.stamp}
    }
    const db=await draftStore()
    try{
        const current=await new Promise((resolve,reject)=>{
            const tx=db.transaction('changes',e.op==='read'?'readonly':'readwrite')
            const store=tx.objectStore('changes')
            tx.onabort=()=>reject(tx.error)
            if(e.op==='purge'){
                const keep=new Set(e.keep), writing=new Set(e.writing), present=[]
                const cursor=store.openKeyCursor(IDBKeyRange.bound(e.scope,[...e.scope,[]]))
                cursor.onsuccess=()=>{
                    const row=cursor.result
                    if(!row)return
                    const id=row.key.slice(e.scope.length).join('/')
                    if(e.scope.length===2 && row.key[3]==='writing'){
                        if(!writing.has(row.key[2]))store.delete(row.key)
                    }else if(keep.has(id))present.push(id)
                    else store.delete(row.key)
                    row.continue()
                }
                tx.oncomplete=()=>resolve(present)
                return
            }
            const lookup=store.get(e.scope)
            lookup.onsuccess=()=>{
                if(e.op!=='write')return
                // Do not overwrite a newer correction from a second tab.
                if((lookup.result?.stamp||'')!==e.previous)return tx.abort()
                if(record)store.put(record,e.scope)
                else store.delete(e.scope)
            }
            tx.oncomplete=()=>resolve(e.op==='read'?lookup.result:null)
        })
        if(e.op==='purge')return current
        if(!current)return null
        const bytes=await crypto.subtle.decrypt({name:'AES-GCM',iv:current.iv,additionalData:aad},current.key,current.cipher)
        const data=JSON.parse(new TextDecoder().decode(bytes))
        if(data.stamp!==current.stamp)throw Error()
        return data
    }finally{db.close()}
}
function draftEffect(e,deliver){
    draftQueue=draftQueue.then(()=>draftIO(e)).then(data=>{
        if(e.ticket)deliver('offline-result',JSON.stringify({ticket:e.ticket,ok:true,data}))
    }).catch(()=>{
        if(e.ticket)deliver('offline-result',JSON.stringify({ticket:e.ticket,ok:false}))
    })
    return draftQueue
}
async function effect(e,deliver){
    if(e.kind==='a:wizard-stop' || e.kind==='logout'){
        ++catalogueEpoch
        cancelCatalogue?.()
        clearTimeout(catalogueExpiry)
        artPicker?.cancel()
    }
    if(e.kind==='draft'&&!demo)return draftEffect(e,deliver)
    if(e.kind==='pause-list'&&!demo){
        try{localStorage.setItem(pauseKey,JSON.stringify(e.list))}
        catch{deliver('error','The offline setting will only last until reload.')}
        return
    }
    if(e.kind==='graph-bookmarks'){
        try{sessionStorage.setItem(graphKey,JSON.stringify(e.list))}
        catch{deliver('error','Saved views will only last until reload.')}
        return
    }
    if(e.kind==='device-zoom'){
        try{(demo?sessionStorage:localStorage).setItem(zoomKey,JSON.stringify(e.pair))}
        catch{deliver('error','Zoom will only last until you reload this page.')}
        return
    }
    if(e.kind==='logout'){
        epoch++
        clearGraph()
        if(demo)sessionStorage.removeItem(demoKey)
        else{
            sessionStorage.removeItem('pwq.token'+base)
            sessionStorage.removeItem('pwq.qr'+base)
            refreshAfter(null)
            watch(null)
            if(e.user)await draftEffect({op:'purge',scope:[e.user]},deliver)
            const {sessionEffect}=await import('./session-host.js')
            await sessionEffect({kind:'s:stop'},()=>{},'')
        }
        sessionStorage.removeItem(graphKey)
        sessionStorage.removeItem(selectionKey)
        location.replace(base+'/')
        return
    }
    if(e.kind==='licenses'){
        try{
            const response=await fetch(base+'/licenses.json',{mode:'same-origin',redirect:'error',credentials:'omit'})
            deliver('a:license-data',response.ok?await response.text():'')
        }catch{deliver('a:license-data','')}
        return
    }
    if(e.kind==='file')return pickFile(e,deliver)
    if(demo){
        if(e.kind==='save'){
            if(e.slot!==slot())return location.reload()
            try {
                sessionStorage.setItem(demoKey,JSON.stringify({slot:e.slot,data:e.data}))
                if(e.confirm)deliver('stored','ok')
            } catch {
                deliver(e.confirm?'stored':'error','Tab storage is full or disabled.')
            }
        }
        if(e.kind!=='n:chord')return
    }
    if(e.kind==='download'){
        const link=document.createElement('a')
        link.href=URL.createObjectURL(new Blob([e.text],{type:e.name==='PWQ-session.ics'?'text/calendar;charset=utf-8':'application/octet-stream'}))
        link.download=e.name
        link.click()
        setTimeout(()=>URL.revokeObjectURL(link.href),60000)
        return
    }
    if(e.kind==='editor')return location.assign(base+'/editor/?'+new URLSearchParams(e.params))
    if(e.kind==='selection'){
        sessionStorage.setItem(selectionKey,JSON.stringify({workspace:e.workspace,session:e.session}))
        return
    }
    if(e.kind==='login')return sessionStorage.setItem('pwq.token'+base,e.token)
    if(e.kind==='refresh-timer')return refreshAfter(e.ms)
    if(e.kind==='watch')return watch(e.path)
    if(e.kind==='request' && e.tag==='a:plan-location')
        return (await import('./account-host.js')).billingRequest(e,token,deliver)
    if(e.kind==='request')return request(e,deliver)
    if(e.kind.startsWith('a:'))return (await import('./account-host.js')).accountEffect(e,deliver)
    if(e.kind.startsWith('s:'))return (await import('./session-host.js')).sessionEffect(e,deliver,token())
    if(e.kind.startsWith('n:'))return (await import('./notebook-host.js')).notebookEffect(e,deliver)
}
globalThis.pwqEffects = json => {
    const generation=epoch
    const deliver=(action,value)=>{if(epoch===generation)send(action,value)}
    queueMicrotask(()=>{
        for(const e of JSON.parse(json)){
            if(epoch!==generation)break
            effect(e,deliver).catch(()=>deliver('error','This browser operation could not be completed.'))
        }
    })
}
globalThis.studio_open = async ok => {
    if (!ok) return failure()
    try {
        let boot
        if(demo) {
            const auto=location.hash==='#pwq-demo'
            if(auto)history.replaceState(null,'',location.pathname+location.search)
            let saved
            try {saved=JSON.parse(sessionStorage.getItem(demoKey))} catch { /* start at sign-in */ }
            boot={demo,auto,saved,slot:period,clock:clock()}
            const tick=()=>{if(slot()!==period)location.reload();else {portal_tick(clock());const t=surface?.querySelector('[data-clock]');if(t)t.textContent=clock()}}
            setInterval(tick,1000)
            window.addEventListener('pageshow',tick)
        }else{
            const {accountBoot}=await import('./account-host.js')
            boot={demo,origin:location.origin,base,authenticated:!!token(),...accountBoot()}
            try{boot.paused=JSON.parse(localStorage.getItem(pauseKey))}catch{ /* private browser */ }
            if(token())try{boot.selection=JSON.parse(sessionStorage.getItem(selectionKey))}catch{ /* use the first permitted session */ }
        }
        try{boot.graphBookmarks=JSON.parse(sessionStorage.getItem(graphKey))}catch{ /* fresh view */ }
        boot.route=routeToken(boot.returnRoute || initial)
        try{boot.deviceZoom=JSON.parse((demo?sessionStorage:localStorage).getItem(zoomKey))}catch{ /* default zoom */ }
        if(!demo)document.addEventListener('visibilitychange',()=>{
            refreshTick()
            if(!document.hidden && token())send('profile-refresh')
        })
        if(!demo){
            window.addEventListener('offline',()=>send('network','offline'))
            window.addEventListener('online',()=>{send('watch');refreshTick()})
        }
        const compact=matchMedia('(max-width: 700px)')
        boot.compact=compact.matches
        compact.addEventListener('change',()=>send('compact',String(compact.matches)))
        boot.languages=navigator.languages
        portal_event('boot',JSON.stringify(boot))
        if(!demo)fetch(base+'/editor/index.html',{method:'HEAD',redirect:'error'})
            .then(r=>{if(r.ok)send('editor-ready')}).catch(()=>{})
        document.addEventListener('keydown',event=>{
            if(event.key==='Escape'&&!event.isComposing&&!event.defaultPrevented)send('escape')
        })
    } catch { failure() }
}
init({module_or_path:document.getElementById('pwq-binary').href})
    .then(exports=>{performance.mark('pwq-wasm-ready'); return exports})
    .then(()=>launch_portal()).catch(failure)

// The Rust renderer creates native controls. Keep them as canvas fallback
// content until keyboard users bring the same elements into the reading view.
// Sign-in always uses the visible browser form, including password managers.
const reader = document.createElement('section')
reader.id='pwq-reader'
reader.tabIndex=-1
const switchView=document.createElement('button')
switchView.id='pwq-switch'
switchView.type='button'
switchView.hidden=true
// Keep this browser-only focus shortcut outside the replaceable surface.
// It never navigates, writes a fragment or activates a Rust command.
const skip=document.createElement('button')
skip.id='pwq-skip'
skip.type='button'
skip.hidden=true
skip.textContent='Skip to content'
function pageContent(){
    const view=reader.querySelector('main [data-page-view]')
    return view?.matches('[data-preferences]')?view:view?.lastElementChild
}
skip.onclick=()=>{
    const target=pageContent()
    if(!target || target.closest('[inert]'))return
    if(!target.hasAttribute('tabindex'))target.tabIndex=-1
    target.focus()
}
function updateSkip(){
    skip.hidden=!reader.isConnected || !pageContent() || !!reader.querySelector('[role=dialog]')
}
document.body.append(switchView,skip)
let surface, login=false, reading=false
// History stores only opaque view destinations. The mounted Rust controller
// checks access again. Never resurrect account, workspace or draft snapshots.
const documentId=performance.timeOrigin
let destination, restoring
function recordDestination(route,scope){
    const sameScope=destination?.scope===scope
    if(!restoring && sameScope && destination.route===route)return
    const push=!restoring && sameScope && destination.route && route
    const index=restoring?.index ?? (push?destination.index+1:0)
    // A browser can throttle history writes. Navigation must still work.
    try{
        if(restoring && restoring.route!==route && sameScope && destination.route===route){
            // Rust refused the transition (for example an unsaved draft).
            // Return to this entry without overwriting the previous page.
            const delta=destination.index-index
            if(delta){history.go(delta);return}
        }
        const next={documentId,route,scope,index}
        // Leave a signed-out deep link in place until Rust resolves the catalogue.
        const path=route?page(route):location.pathname
        if(push)history.pushState(next,'',path)
        else history.replaceState(next,'',path)
        fallback.pathname=path
        fallback.hash=''
        loading.querySelector('a').href=fallback.href
        destination=next
    }catch{ destination=undefined }
}
window.addEventListener('popstate',({state})=>{
    if(!destination?.route || state?.documentId!==documentId || state.scope!==destination.scope ||
        typeof state.route!=='string' || !Number.isSafeInteger(state.index)){
        // Never replay a previous workspace's intent into the current one.
        if(destination?.route)history.replaceState(destination,'',page(destination.route))
        return
    }
    if(state.route===destination.route){destination=state;return}
    restoring=state
    try{send('history',state.route)}finally{restoring=undefined}
})

// GPUI owns the main canvas. Draw just the navigation in a 2D layer,
// keeping the same Rust-generated elements in every presentation mode.
const navigation=document.createElement('div')
navigation.id='pwq-navigation'
let disposeNav, slots=[], measured=0
globalThis.pwqNavigationHeight=()=>measured=navigation.offsetHeight
globalThis.pwqPositionNavigation=(y,theme)=>{
    const top=y+'px', name=['dark','light','contrast'][theme]
    if(navigation.style.top!==top)navigation.style.top=top
    if(navigation.dataset.theme!==name)navigation.dataset.theme=name
}
const resized=()=>{
    if(navigation.offsetHeight!==measured)portal_resize_navigation()
}
if(typeof ResizeObserver==='function')new ResizeObserver(resized).observe(navigation)
else window.addEventListener('resize',resized)
const groups='[data-section-tabs],[data-knowledge-nav]'
function moveNavigation(shown){
    if(shown){
        for(const [slot,row] of slots)slot.replaceWith(row)
        slots=[]
    }else if(slots.length && surface.contains(slots[0][0]))return
    else{
        slots=[...surface.querySelectorAll(groups)].map(row=>{
            const slot=document.createComment('navigation')
            row.replaceWith(slot)
            return [slot,row]
        })
    }
    if(!slots.length){
        disposeNav?.()
        disposeNav=undefined
        navigation.remove()
        return
    }
    const rows=slots.map(([,row])=>row)
    if(!navigation.isConnected)document.body.append(navigation)
    if(disposeNav)disposeNav.update(rows)
    else disposeNav=mountNavigation(navigation,rows)
}
const live=el=>surface?.contains(el)||navigation.contains(el)
const control=(root,id)=>root?.querySelector('[data-control="'+Number(id)+'"]')
function chooseView(enabled,focus){
    reading=enabled
    const canvas=hybrid?null:document.querySelector('body > canvas')
    // Preferences shares the same live form and focus owner in both hosts.
    const form=login||!!surface?.querySelector('[data-preferences]')
    const shown=!canvas||form||reading
    moveNavigation(shown)
    if(shown){
        if(!reader.isConnected)document.body.append(reader)
        if(surface.parentNode!==reader)reader.replaceChildren(surface)
    }else{
        if(surface.parentNode!==canvas)canvas.replaceChildren(surface)
        reader.remove()
    }
    if(canvas)canvas.inert=shown
    // The separate IME textarea belongs to GPUI, never to a native form.
    for(const ime of document.querySelectorAll('body > textarea'))ime.inert=shown
    switchView.hidden=form||!canvas
    switchView.textContent=reading?'Return to canvas':'Keyboard and screen reader view'
    switchView.setAttribute('aria-pressed',String(reading&&!form))
    updateSkip()
    if(focus)(shown?reader:canvas).focus()
}
switchView.onclick=()=>{
    // Reconcile any unsubmitted field values when changing input methods.
    send('refresh-view')
    chooseView(!reading,true)
}
let returnIndex=-1, sessionScroll
const narrowSession=matchMedia('(max-width: 700px)')
function sessionSheet(root) {
    const panel=root?.querySelector('.session-tools')
    if (!panel) return
    if (narrowSession.matches) {
        panel.setAttribute('role','dialog')
        panel.setAttribute('aria-modal','true')
        panel.setAttribute('aria-label',panel.querySelector('h2').textContent)
        for (let child=panel;child && child!==root;child=child.parentElement) {
            for (const sibling of child.parentElement.children) {
                if (sibling!==child && !sibling.inert) { sibling.inert=true; sibling.dataset.sessionInert='' }
            }
        }
        if(!panel.contains(document.activeElement)) panel.querySelector('button')?.focus({preventScroll:true})
    } else if (panel.getAttribute('role')==='dialog') {
        for(const el of root.querySelectorAll('[data-session-inert]')) {el.inert=false; delete el.dataset.sessionInert}
        panel.removeAttribute('role')
        panel.removeAttribute('aria-modal')
        panel.removeAttribute('aria-label')
    }
}
narrowSession.addEventListener('change',()=>{sessionSheet(surface); updateSkip()})

// The Rust feed offers overlapping windows through the same controls used by
// keyboard readers. Measure only the two edges while scrolling. Preserve the
// screen position of an overlapping card using its frame-local control handle.
let readingAnchor
if (hybrid) {
    reader.addEventListener('click',event=>{
        const edge=event.target.closest('.feed-edge')
        if(!edge)return
        const bounds=reader.getBoundingClientRect()
        const cards=edge.closest('.session-feed').querySelectorAll('article')
        const card=Array.from(cards).find(row=>{
            const rect=row.getBoundingClientRect()
            return rect.bottom>bounds.top && rect.top<bounds.bottom
        }) ?? (edge.matches('.feed-later') ? cards[cards.length-1] : cards[0])
        if(card)readingAnchor={id:card.dataset.control,top:card.getBoundingClientRect().top}
    },true)
    let frame
    reader.addEventListener('scroll',()=>{
        if(!narrowSession.matches || frame)return
        frame=requestAnimationFrame(()=>{
            frame=0
            const feed=surface?.querySelector('.session-feed')
            if(!feed || feed.closest('[inert]') || surface.querySelector('[role=dialog]') ||
                window.getSelection()?.toString() || (CSS.supports('selector(:popover-open)') && feed.querySelector('.session-extras:popover-open')))return
            const bounds=reader.getBoundingClientRect()
            const later=feed.querySelector('.feed-later')
            const earlier=feed.querySelector('.feed-earlier')
            if(later && later.getBoundingClientRect().top<bounds.bottom+300)later.click()
            else if(earlier && earlier.getBoundingClientRect().bottom>bounds.top-300)earlier.click()
        })
    },{passive:true})
}

// Retain geometry only within the active campaign. No document IDs, text or
// positions leave memory. Hidden mobile sections have no scroll box to save.
const readingPositions=new Map()
let positionScope
function rememberReadingPositions(scope){
    if(positionScope!==scope){
        positionScope=scope
        readingPositions.clear()
        return
    }
    for(const el of surface?.querySelectorAll('.journal-collections,.journal-inspector,.note-index,.lanes,.lane-cards')??[]){
        if(!el.getClientRects().length)continue
        const key=readingPositionKey(el)
        readingPositions.set(key,[el.scrollLeft,el.scrollTop])
    }
}
function readingPositionKey(el){
    const lane=el.closest('.lane')
    const laneIndex=lane?[...lane.parentElement.children].indexOf(lane):0
    return [el.className,Boolean(el.closest('.notebook-screen')),laneIndex].join('/')
}
function restoreReadingPositions(next){
    for(const el of next.querySelectorAll('.journal-collections,.journal-inspector,.note-index,.lanes,.lane-cards')){
        const offset=readingPositions.get(readingPositionKey(el))
        if(offset)el.scrollTo(...offset)
    }
    for(const stamp of next.querySelectorAll('time.discussion-time')){
        const date=new Date(stamp.textContent)
        if(!Number.isFinite(date.getTime()))continue
        stamp.dateTime=date.toISOString()
        stamp.textContent=date.toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'})
    }
}
globalThis.pwqPresent=(next,gate,focus,route,scope)=>{
    if(next.lang)document.documentElement.lang=next.lang
    recordDestination(route,scope)
    for(const property of next.style) if(property.startsWith('--pwq-')) navigation.style.setProperty(property,next.style.getPropertyValue(property))
    for(const property of next.style) if(property.startsWith('--pwq-')) reader.style.setProperty(property,next.style.getPropertyValue(property))
    const active=document.activeElement
    const previous=live(active)?active:null
    const navGroup=navigation.contains(active)?active.closest(groups):null
    const navSelector=navGroup?.hasAttribute('data-knowledge-nav')?'[data-knowledge-nav]':'[data-section-tabs]'
    const oldLogin=login
    const buttons=surface?.querySelectorAll('button')
    const oldDialog=surface?.querySelector('[role=dialog]')
    const dialog=next.querySelector('[role=dialog]')
    if(dialog&&!oldDialog && previous) returnIndex=[...buttons].indexOf(previous)
    if (hybrid && !oldDialog && dialog && surface?.querySelector('.session')) {
        sessionScroll={scope,route,top:reader.scrollTop}
        const sessionTrigger=previous?.closest('.session-extras')?.previousElementSibling
        if (sessionTrigger?.offsetWidth) returnIndex=[...buttons].indexOf(sessionTrigger)
    }
    const panelScroll=surface?.querySelector('.session-tools')?.scrollTop
    const openActions=hybrid && CSS.supports('selector(:popover-open)') ?
        surface?.querySelector('.session-extras:popover-open')?.id : null
    const selection=previous?.selectionStart==null?null:[previous.selectionStart,previous.selectionEnd]
    // Preserve a live password input across provider discovery. Never copy
    // its value into a DOM attribute, presentation snapshot or JS cache.
    for(const fresh of next.querySelectorAll('input[data-retain]')){
        const current=control(surface,fresh.dataset.control)
        if(current?.type==='password')fresh.replaceWith(current)
    }
    login=gate
    clearGraph()
    if(hybrid)rememberReadingPositions(scope)
    surface?.remove()
    surface=next
    chooseView(reading,false)
    if(hybrid){
        restoreReadingPositions(next)
        presentGraph(next)
        sessionSheet(next)
        if(readingAnchor){
            const card=control(next,readingAnchor.id)
            if(!focus && !dialog && card?.matches('.session-feed article'))
                reader.scrollTop+=card.getBoundingClientRect().top-readingAnchor.top
            readingAnchor=undefined
        }
        globalThis.pwqAudioWindow?.()
        updateSkip()
        const panel=next.querySelector('.session-tools')
        if(panel && panelScroll)panel.scrollTop=panelScroll
        if(openActions && !panel && previous?.closest('.session-extras')===null){
            document.getElementById(openActions)?.showPopover?.()
        }
        if(sessionScroll && !dialog) {
            if (sessionScroll.scope===scope && sessionScroll.route===route && !focus)reader.scrollTop=sessionScroll.top
            sessionScroll=undefined
        }
        if(dialog){
            // Keep the current modal reachable and its background inert.
            for(let child=dialog;child && child!==next;child=child.parentElement)
                for(const sibling of child.parentElement.children)
                    if(sibling!==child)sibling.inert=true
        }
    }
    if(loading.hidden===false)performance.mark('pwq-presented')
    loading.hidden=true
    if(!reader.isConnected){
        const search=control(navigation,focus)
        if(search?.matches('input[type=search]')){
            search.focus()
            return
        }
        if(control(next,focus)?.matches('input[type=search]')){
            // The GPUI field receives text through its mirror, even when
            // Find was requested from a DOM tab or immediately after a form.
            document.querySelector('body > textarea')?.focus({preventScroll:true})
            return
        }
        if(navGroup){
            const group=navigation.querySelector(navSelector)
            if(active.matches('input[type=search]')){
                const query=group?.querySelector('input[type=search]')
                query?.focus({preventScroll:true})
                if(selection)query?.setSelectionRange(...selection)
                return
            }
            const matching=[...group?.querySelectorAll('button')??[]].find(b=>b.textContent===active.textContent)
            const selected=matching || group?.querySelector('[aria-pressed=true]')
            selected?.focus({preventScroll:true})
        }
        return
    }
    if(hybrid && next.querySelector('.session-tools[aria-modal]')) {
        const target=control(next,previous?.dataset.control)
        if(target?.closest('.session-tools'))target.focus({preventScroll:true})
        return
    }
    const returning=oldDialog&&!dialog
    // The track picker and jump control come and go before the player
    // disclosure, so its numeric control handle can change on expansion.
    const playerToggle=!dialog && previous?.matches('.audio-details') && next.querySelector('.audio-details')
    const target=control(next,focus) || playerToggle || control(next,previous?.dataset.control)
        || (returning && next.querySelectorAll('button')[returnIndex])
    if(returning)returnIndex=-1
    if(target){
        target.focus({preventScroll:!focus})
        if(target===playerToggle && previous.ariaExpanded==='false' && target.ariaExpanded==='true')
            target.closest('.audio-player').scrollIntoView({block:'nearest'})
        // A partly visible heading may already be below the fold for its content.
        if(focus && target.matches('.jump-target,[data-turn-start]'))target.scrollIntoView({block:'start'})
        if(selection && target.selectionStart!=null){
            if(target.matches('[data-find] input') && target.value!==previous.value)
                target.setSelectionRange(target.value.length,target.value.length)
            else target.setSelectionRange(...selection)
            if(target.matches('[data-find] input'))showFind(target)
        }
    }else if(dialog&&!oldDialog){
        dialog.querySelector('button,input,textarea')?.focus()
    }else if(previous||oldLogin!==login){
        reader.focus()
    }
}
// Keep the native picker (and text selection/undo) alive during a drag.
// Rust resolves the sample colours and supplies the paired field's value.
globalThis.pwqPreviewInk=(id,css,colour)=>{
    const source=control(surface,id)
    const row=source?.closest('[data-theme-ink]')
    if(!row)return
    row.closest('[data-theme-column]').querySelector('[data-theme-preview]').style.cssText=css
    for(const field of row.querySelectorAll('input'))if(field!==source)field.value=colour
}
function nativeInput(el,kind,value=''){
    if(!live(el)||el.disabled||el.readOnly)return
    if(demo && period!==slot()){location.reload();return}
    try{portal_input(Number(el.dataset.control),kind,value)}catch{failure()}
}
// Select-only comboboxes retain focus on the trigger while moving the
// accessible cursor. Escape, Tab and light dismissal never edit the draft.
const pickerKeys=new WeakMap()
function focusOption(trigger,option){
    if(!option)return
    const menu=trigger.nextElementSibling
    menu.querySelector('[data-current]')?.removeAttribute('data-current')
    option.setAttribute('data-current','')
    trigger.setAttribute('aria-activedescendant',option.id)
    const top=option.offsetTop, bottom=top+option.offsetHeight
    if(top<menu.scrollTop)menu.scrollTop=top
    else if(bottom>menu.scrollTop+menu.clientHeight)menu.scrollTop=bottom-menu.clientHeight
}
function closePicker(trigger,option){
    const menu=trigger.nextElementSibling
    if(menu.hidden)return
    menu.hidden=true
    pickerKeys.delete(trigger)
    trigger.setAttribute('aria-expanded','false')
    trigger.removeAttribute('aria-activedescendant')
    if(option)nativeInput(trigger,'change',option.dataset.optionValue)
}
function openPicker(trigger){
    if(trigger.disabled)return
    trigger.focus({preventScroll:true})
    const menu=trigger.nextElementSibling
    menu.hidden=false
    const rect=trigger.getBoundingClientRect()
    menu.style.removeProperty('--room')
    menu.style.setProperty('--available-width',Math.max(0,rect.right-8)+'px')
    const below=innerHeight-rect.bottom-12, above=rect.top-12
    const up=below<menu.offsetHeight && above>below
    menu.toggleAttribute('data-up',up)
    menu.style.setProperty('--room',Math.max(0,up?above:below)+'px')
    trigger.setAttribute('aria-expanded','true')
    focusOption(trigger,menu.querySelector('[aria-selected=true]')||menu.firstElementChild)
}
function pickerKey(event,trigger){
    if(event.altKey||event.metaKey||event.ctrlKey||event.isComposing)return
    const menu=trigger.nextElementSibling, key=event.key
    if(key==='Tab'||key==='Escape'){
        if(key==='Escape'&&!menu.hidden)event.preventDefault()
        closePicker(trigger)
        return
    }
    if(key==='Enter'||key===' '){
        event.preventDefault()
        if(!event.repeat){
            if(menu.hidden)openPicker(trigger)
            else closePicker(trigger,menu.querySelector('[data-current]:not([aria-disabled])'))
        }
        return
    }
    if(key.length!==1&&!['ArrowUp','ArrowDown','Home','End'].includes(key))return
    event.preventDefault()
    if(menu.hidden)openPicker(trigger)
    const options=[...menu.querySelectorAll('[role=option]:not([aria-disabled])')]
    const index=options.findIndex(o=>o.hasAttribute('data-current'))
    if(key==='ArrowUp')focusOption(trigger,options[Math.max(0,index-1)])
    else if(key==='ArrowDown')focusOption(trigger,options[index+1])
    else if(key==='Home')focusOption(trigger,options[0])
    else if(key==='End')focusOption(trigger,options.at(-1))
    else{
        const previous=pickerKeys.get(trigger)
        const prefix=previous && event.timeStamp-previous.time<800 ? previous.prefix : ''
        const text=(prefix+key).toLocaleLowerCase()
        pickerKeys.set(trigger,{prefix:text,time:event.timeStamp})
        focusOption(trigger,options.find(o=>o.textContent.toLocaleLowerCase().startsWith(text)))
    }
}
document.addEventListener('pointerdown',event=>{
    const active=document.activeElement
    if(active?.matches('[data-pref-picker] [aria-expanded=true]')&&!active.parentElement.contains(event.target))
        closePicker(active)
})
document.addEventListener('mousedown',event=>{
    if(event.target.closest('[data-pref-picker] [role=listbox]'))event.preventDefault()
})
document.addEventListener('focusout',({target})=>{
    if(target.matches('[data-pref-picker] button'))closePicker(target)
})
document.addEventListener('keydown',event=>{
    if(event.target.matches?.('[data-pref-picker] button'))pickerKey(event,event.target)
})
// Rust owns the active term, candidate list and selection. The host only
// forwards interaction at the caret and keeps the chosen option visible.
function showFind(input){
    const menu=input.nextElementSibling
    const open=!!menu && input.selectionStart===input.value.length
    input.setAttribute('aria-expanded',String(open))
    if(open)menu.querySelector('[aria-selected=true]')?.scrollIntoView({block:'nearest'})
}
document.addEventListener('focusout',({target})=>{
    if(target.matches('[data-find] input'))target.setAttribute('aria-expanded','false')
})
document.addEventListener('mousedown',event=>{
    if(event.target.closest('[data-find] [data-choice]'))event.preventDefault()
})
document.addEventListener('focusin',event=>{
    if(event.target.matches('[data-find] input'))showFind(event.target)
    if(surface?.contains(event.target)&&!reader.isConnected){
        const el=event.target
        chooseView(true,false)
        el.focus()
    }
})
document.addEventListener('click',event=>{
    const map=event.target.closest('.atlas-editor .atlas-cover')
    if(map){
        const field=map.closest('.atlas-editor').querySelector('input.atlas-position')
        const {left,top,width,height}=map.getBoundingClientRect()
        if(field && width && height){
            const x=Math.round(100*(event.clientX-left)/width)
            const y=Math.round(100*(event.clientY-top)/height)
            nativeInput(field,'change',x+','+y)
        }
        return
    }
    if(hybrid && event.target.closest('.open-find')){
        const input=event.target.closest('.session-toolbar').querySelector('[data-find] input')
        input.focus()
        return
    }
    const picker=event.target.closest('[data-pref-picker]')
    if(picker){
        event.preventDefault() // Suppress the wrapping label's second click.
        const trigger=picker.querySelector('button')
        if(event.target===trigger){
            if(trigger.nextElementSibling.hidden)openPicker(trigger)
            else closePicker(trigger)
        }else if(event.target.matches('[role=option]:not([aria-disabled])')){
            closePicker(trigger,event.target)
        }
        return
    }
    if(event.target.matches('[data-find] input'))showFind(event.target)
    const choice=event.target.closest('[data-find] [data-choice]')
    if(choice){
        const field=choice.closest('[data-find]').querySelector('input')
        if(field.getAttribute('aria-expanded')==='true')nativeInput(field,'choose',choice.dataset.choice)
        return
    }
    if(hybrid && event.target.closest('[data-theme-cycle]')){
        try{portal.portal_theme();surface.querySelector('[data-theme-cycle]')?.focus()}catch{failure()}
        return
    }
    const el=event.target.closest('button[data-control]')
    if(el && live(el) && el.type!=='submit'){
        if(el.form)for(const field of el.form.querySelectorAll('input'))nativeInput(field,'input',field.value)
        nativeInput(el,'click')
    }
})
document.addEventListener('submit',event=>{
    const form=event.target
    if(!surface?.contains(form))return
    event.preventDefault()
    for(const field of form.querySelectorAll('input'))nativeInput(field,'input',field.value)
    nativeInput(event.submitter || form.querySelector('button[type=submit]'),'click')
})
document.addEventListener('compositionend',({target:el})=>{
    if(el.matches('[data-find] input'))nativeInput(el,'input',el.value)
})
document.addEventListener('input',({target:el,isComposing})=>{
    if(isComposing && el.matches('[data-find] input'))return
    if(el.matches('textarea,input:not([type=checkbox],[type=radio])'))nativeInput(el,'input',el.value)
})
document.addEventListener('change',({target:el})=>{
    if(el.matches('select'))nativeInput(el,'change',el.value)
    if(el.matches('input[type=radio],input[type=checkbox]'))nativeInput(el,'click')
})
document.addEventListener('select',({target:el})=>{
    if(el.matches?.('textarea'))nativeInput(el,'selection',el.selectionStart+','+el.selectionEnd)
})
function shortcutKey(event){
    return (event.ctrlKey !== event.metaKey) && event.key.toLowerCase()==='k' ? 'Mod+K' : event.key
}
function shortcutCandidate(event){
    return surface && !login && !event.isComposing && !event.defaultPrevented && !event.repeat &&
        !event.altKey && !event.shiftKey && ((!event.metaKey && !event.ctrlKey) || shortcutKey(event)==='Mod+K')
}
// GPUI consumes printable keys on its IME mirror before they bubble.
// Ask the canvas host about focus before handling a shortcut there.
if(!hybrid)document.addEventListener('keydown',event=>{
    if(reader.isConnected || !event.target.matches?.('body > textarea') || !shortcutCandidate(event))return
    if(demo && period!==slot()){location.reload();return}
    try{
        if(portal.portal_canvas_shortcut(shortcutKey(event),performance.now())){
            event.preventDefault()
            event.stopPropagation()
        }
    }catch{failure()}
},true)
document.addEventListener('keydown',event=>{
    const el=event.target
    // Arrow navigation only moves focus. Loading a different campaign view
    // requires deliberate activation, just like clicking the visible button.
    const strip=el.parentElement
    if(!event.isComposing && !event.defaultPrevented && !event.altKey && !event.metaKey &&
        !event.ctrlKey && !event.shiftKey && live(el) && strip?.matches(groups) &&
        el.matches('button[aria-pressed]')){
        const buttons=[...strip.querySelectorAll(':scope > button[aria-pressed]:enabled')]
        const index=buttons.indexOf(el)
        const target={ArrowLeft:buttons.at(index-1),ArrowRight:buttons[(index+1)%buttons.length],
                      Home:buttons[0],End:buttons.at(-1)}[event.key]
        if(target instanceof HTMLButtonElement){
            event.preventDefault()
            target.focus()
            return
        }
    }
    if(shortcutCandidate(event) &&
        !el.closest?.('textarea,input,select,[contenteditable],[role=dialog],[role=combobox],[role=textbox],audio,video') &&
        (!el.closest?.('button,a,[role=button]') || /^[a-z0-9]$/i.test(event.key))){
        if(demo && period!==slot()){location.reload();return}
        try{
            const rows=reader.querySelectorAll('[data-turn-start]')
            const viewport=reader.getBoundingClientRect()
            const visible=row=>{
                const r=(row.parentElement||row).getBoundingClientRect()
                return r.bottom>Math.max(0,viewport.top) && r.top<Math.min(innerHeight,viewport.bottom)
            }
            // A focused turn can be at the end of the scrollable area.
            const row=[...rows].find(r=>r===el&&visible(r)) || [...rows].find(visible)
            if(portal.portal_shortcut(shortcutKey(event),Number(row?.dataset.control)||0,performance.now())){event.preventDefault();return}
        }catch{failure();return}
    }
    if(!surface?.contains(el)||event.isComposing)return
    if(hybrid && event.key==='Escape' && el.closest('.session-tools[aria-modal]')){
        event.preventDefault()
        el.closest('.session-tools').querySelector('.tools-close').click()
        return
    }
    if(el.matches('[data-pref-tabs] [role=tab]') && !event.altKey && !event.ctrlKey && !event.metaKey){
        const tabs=[...el.parentElement.querySelectorAll('[role=tab]')]
        const index=tabs.indexOf(el)
        const next={ArrowLeft:(index+tabs.length-1)%tabs.length,ArrowRight:(index+1)%tabs.length,Home:0,End:tabs.length-1}[event.key]
        if(tabs[next]){
            event.preventDefault()
            tabs[next].focus()
            tabs[next].click()
            return
        }
    }
    if(el.matches('[data-swatch]') && !event.altKey && !event.ctrlKey && !event.metaKey){
        const current=Number(el.dataset.swatch)
        const next=portal.portal_swatch_destination(current,event.key)
        if(next!==current){
            event.preventDefault()
            el.closest('[data-swatch-grid]').querySelector('[data-swatch="'+next+'"]').focus()
            return
        }
    }
    if(el.matches('[data-find] input') && !event.altKey && !event.metaKey && !event.ctrlKey && !event.shiftKey){
        if(['ArrowLeft','ArrowRight','Home','End'].includes(event.key))el.setAttribute('aria-expanded','false')
        const intent={ArrowDown:'next',ArrowUp:'previous',Escape:'dismiss'}[event.key]
        if(intent && el.getAttribute('aria-expanded')==='true'){
            event.preventDefault()
            nativeInput(el,intent)
            return
        }
        if(event.key==='Enter' && el.selectionStart!==el.value.length)return
    }
    if(event.key==='Tab' && el.closest('[role=dialog]')){
        const dialog=el.closest('[role=dialog]')
        const fields=[...dialog.querySelectorAll('button:enabled,input:enabled,select:enabled,textarea:enabled,a[href],[tabindex]')]
            .filter(node=>node.tabIndex>=0 && !node.closest('[inert]') && node.checkVisibility({visibilityProperty:true}))
        if(fields.length && el===(event.shiftKey?fields[0]:fields.at(-1))){
            event.preventDefault()
            ;(event.shiftKey?fields.at(-1):fields[0]).focus()
        }
    }
    const chord=event.shiftKey?'shift-enter':'enter'
    if(event.key==='Enter' && (el.dataset.submit===chord || el.matches('input:not(form input,[type=color])'))){
        event.preventDefault()
        nativeInput(el,chord)
    }
})
