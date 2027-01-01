// The server prepends the shared label subset at compile time. Plain JS test
// harnesses and unbundled previews fall back to the English source keys.
function browserLanguage(preferences, catalogs) {
    for (const preference of preferences) {
        const code=preference.toLowerCase().split('-')[0]
        const key=code==='zh'?'zh-CN':code
        if(Object.hasOwn(catalogs,key))return key
    }
    return 'en'
}
const labels=typeof pwqMessages==='undefined'?{}:pwqMessages
const language=browserLanguage(globalThis.navigator?.languages||[],labels)
function tr(key){
    return Object.hasOwn(labels[language]||{},key)?labels[language][key]:key
}
if(document.documentElement){
    document.documentElement.lang=language
    // Only the initial shell has marked labels. Never translate imported or
    // account-specific data, even when its value matches a catalogue key.
    for(const node of document.querySelectorAll('[data-message]')){
        const label=tr(node.dataset.message)
        if(node.hasAttribute('aria-label'))node.setAttribute('aria-label',label)
        else node.textContent=label
        if(node.hasAttribute('placeholder'))node.placeholder=label
        if(node.hasAttribute('title'))node.title=label
    }
}
const $ = id => document.getElementById(id)
const el = (tag, text, cls) => {
    const node = document.createElement(tag)
    if (text != null) node.textContent = text
    if (cls) node.className = cls
    return node
}
// Only the separate, static /demo bundle contains this factory. Keep its
// local adapter ahead of every credential read and HTTP request.
function serverBase(){return document.body?.dataset?.base || ''}
const demo = typeof lanternDemo === 'function' ? lanternDemo() : null
const token = () => demo ? null : sessionStorage.getItem('pwq.token'+serverBase())
const uid = () => crypto.randomUUID()
let refreshNumber=0, accountNumber=0, jobsCheck
let workspace, catalog, selected, socket, tab = 'Transcript', generation = 0, timer, playing
let discussion, openEntry, materialEditor, unreadPath
const root = () => '/workspaces/' + workspace.id
const sessionPath = () => root() + '/sessions/' + selected.id
const materialsPath = () => root() + '/campaigns/' + selected.campaign_id + '/materials'
function initials(username) {
    const names = username.normalize('NFC').split('@')[0].split(/[^\p{L}\p{N}]+/u).filter(Boolean).map(name=>[...name])
    return (names.length > 1 ? names[0][0]+names.at(-1)[0] : names[0]?.slice(0,2).join('') || '?').toUpperCase()
}
function campaignRole(id) {
    return (catalog?.campaign_roles ?? workspace.campaign_roles)?.[id] ?? workspace.role
}
function ownsCampaign(id) {
    const grants = catalog?.owned_campaigns ?? workspace.owned_campaigns ?? []
    return campaignRole(id)==='owner'||grants.includes(id)
}
function effectiveRole() {
    const id=selected?.campaign_id, role=campaignRole(id)
    return role !== 'gm' && ownsCampaign(id) ? 'owner' : role
}
const editor = () => ['owner','gm','editor'].includes(effectiveRole())
const notice = msg => {
    $('notice').textContent = msg || ''
    $('notice').hidden = !msg
}
function report(error) {
    if ($('popup').open) $('problem').textContent = error.message
    else notice(error.message)
}
function button(label, run, cls) {
    const b = el('button', label, cls)
    b.type = 'button'
    b.onclick = () => Promise.resolve().then(run).catch(report)
    return b
}
// Action icons describe familiar mechanics. Decisions that change an audience
// still name the audience and consequence in the confirmation dialog.
const actionPaths = Object.freeze({
    accept:'M4 12l5 5L20 6',stop:'M5 5l14 14M19 5L5 19',
    edit:'M14 5l5 5M4 20l4-1L21 6l-4-4L4 15z',
    delete:'M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
    refresh:'M20 10a8 8 0 1 0-1.4 7M20 4v6h-6',
    ascending:'M5 4v16m-3-3 3 3 3-3M11 5h3M11 12h7M11 19h11',
    descending:'M5 4v16m-3-3 3 3 3-3M11 5h11M11 12h7M11 19h3',
    next:'M9 5l7 7-7 7',
    previous:'M15 5l-7 7 7 7',
    search:'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5',
    note:'M4 3h16v12l-6 6H4zM14 21v-6h6M8 10h7M11.5 6.5v7',
    highlight:'M6 14l10-11 5 5-10 11zM8 16l-4 4h5l1-2M3 21h18',
    bookmark:'M5 3h14v18l-7-5-7 5z'
})
function actionIcon(name,label,run,style=''){
    const b=button(null,run,('action-icon '+style).trim())
    setActionIcon(b,name,label)
    return b
}
function setActionIcon(b,name,label){
    b.setAttribute('data-glyph',name)
    b.title=label
    b.setAttribute('aria-label',label)
    b.replaceChildren()
    if(name==='eye'||name==='eye-closed'){
        b.append(appIcon(name==='eye'?3:4))
    }else{
        const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
        svg.setAttribute('viewBox','0 0 24 24')
        svg.setAttribute('aria-hidden','true')
        const path=document.createElementNS(svg.namespaceURI,'path')
        path.setAttribute('d',actionPaths[name])
        svg.append(path)
        b.append(svg)
    }
}

function link(label, href) {
    const a = el('a',label)
    a.href = href
    return a
}
function block(parent, cls = 'row') {
    const div = el('div',null,cls)
    parent.append(div)
    return div
}
function reset() {
    if(!demo && typeof turnControls==='function')lastTurn=null
    stopJobCheck()
    microphoneModule?.leave()
    refreshNumber++
    accountNumber++
    sessionStorage.removeItem('pwq.token'+serverBase())
    sessionStorage.removeItem('pwq.qr'+serverBase())
    if(typeof inviteTabs!=='undefined')inviteTabs?.postMessage('leave')
    clearTimeout(timer)
    socket?.close()
    socket = null
    generation++
    workspace = catalog = selected = null
    document.querySelector('.pwq-confirm[open]')?.close()
    $('popup').close()
    for (const id of ['view','workspace','draft','sessions']) $(id).replaceChildren()
    $('library').hidden = $('account').hidden = true
    $('manage').textContent=''
    $('manage').title=tr('Account settings')
    $('manage').setAttribute('aria-label',tr('Account settings'))
    $('gate').hidden = false
    stopAudio()
}
async function request(path, method='GET', body, options={}) {
    if(demo)return demo.request(path,method,body)
    const headers = new Headers(options.headers)
    const secret = token()
    if (secret) headers.set('Authorization','Bearer '+secret)
    if (body && !(body instanceof Blob)) {
        headers.set('Content-Type','application/json')
        body=JSON.stringify(body)
    }
    const response=await fetch(serverBase()+'/api/v1'+path,{method,body,headers,signal:options.signal,mode:'same-origin',redirect:'error',credentials:'same-origin',cache:'no-store'})
    if(secret!==token()) throw Error('Your session changed.')
    if(response.status===401 && secret){
        reset()
        const message=tr('Your server session ended. Sign in again.')
        notice(message)
        throw Object.assign(Error(message),{status:401})
    }
    if(!response.ok) throw Object.assign(Error((await response.json().catch(()=>({}))).error || 'Request failed ('+response.status+')'),{status:response.status})
    if(options.blob) return response.blob()
    return response.status===204 ? null : response.json()
}
if(!demo){
    $('login').onsubmit = async event => {
        event.preventDefault()
        notice('')
        try {
            const values = Object.fromEntries(new FormData(event.target))
            const register=event.submitter?.value==='register'
            if(register || !values.factor)delete values.factor
            event.target.elements.factor.value=''
            event.target.elements.password.value=''
            const code=register?pendingLink():null
            if(register && !code && !openRegistration)return
            if(code)Object.assign(values,{invitation:code,defer_join:true})
            const result=await request(register?'/register':'/login','POST',values)
            if(code)rememberInvitation(code)
            await finishBrowserLogin(result)
        } catch(e) {
            if(e.status===403)$('factor-login').hidden=false
            report(e)
        }
    }
    $('logout').onclick=async()=>{try{await request('/logout','POST')}catch(e){report(e)}finally{reset()}}
}
async function ask(message) {
    const epoch=accountNumber, space=workspace, session=selected?.id, view=generation
    const owner=materialEditor, form=$('draft').onsubmit, secret=token()
    return await confirmAction(message,tr) && epoch===accountNumber && space===workspace &&
        session===selected?.id && view===generation && owner===materialEditor &&
        form===$('draft').onsubmit && secret===token()
}
async function closePopup(){
    if(materialEditor?.tools && !materialEditor.tools.editing())return
    if(materialEditor?.revision && !materialEditor.saved && !await ask('Discard your unsaved changes?'))return
    $('popup').close()
}
$('close').onclick=closePopup
$('popup').oncancel=event=>{event.preventDefault();void closePopup()}
$('popup').onclose=()=>{
    if($('popup').open)return
    discussion=materialEditor=null
    $('draft').oninput=$('draft').onsubmit=null
    $('draft').replaceChildren()
    $('problem').textContent=''
}
function modal(title, action, save) {
    $('heading').textContent = title
    materialEditor=null
    $('draft').oninput=null
    const form = $('draft')
    form.replaceChildren()
    $('problem').textContent=''
    const submit = el('button',action,'primary')
    form.append(submit)
    form.onsubmit = async e => {
        e.preventDefault()
        if(submit.disabled)return
        submit.disabled = true
        try {
            const result = await save(e.submitter)
            if(result!==false && form.contains(submit)) $('popup').close()
        } catch(err) {report(err)}
        finally {submit.disabled=false}
    }
    if(!$('popup').open)$('popup').showModal()
    return (label, value='', kind='input', choices=[])=>{
        const wrapper=el('label',label)
        const field=el(kind)
        for(const option of choices) {
            const [name,key]=Array.isArray(option)?option:[option,option]
            field.add(new Option(name,key))
        }
        field.value=value
        wrapper.append(field)
        submit.before(wrapper)
        return field
    }
}
function showKey(title, value) {
    const f=modal(title,'Done',()=>{})
    const field=f('Copy this private code now. It will not be shown again.',value,'textarea')
    field.readOnly=true
    field.select()
}
let microphoneModule
async function microphone(path,expected){
    const space=workspace, session=selected.id, epoch=accountNumber, title=selected.campaign+' · '+selected.name
    const valid=()=>space===workspace&&epoch===accountNumber&&session===selected?.id&&tab==='Audio'&&editor()&&selected?.access?.edit!==false&&selected?.access?.audio!==false
    microphoneModule??=await import(serverBase()+'/microphone.js')
    if(valid()){
        stopAudio()
        await microphoneModule.show({path,title,request,button,el,ask,expected,valid,refresh:()=>draw()})
    }
}
async function start(preferred) {
    const epoch=++accountNumber
    const spaces=await request('/workspaces')
    const profile=spaces[0] || await request('/account/settings')
    if(epoch!==accountNumber)return
    avatarLabel(profile.display_name||profile.username)
    if(typeof inviteTabs!=='undefined')inviteTabs?.postMessage('ready')
    $('workspace').hidden=!spaces.length
    $('gate').hidden=true
    $('library').hidden=$('account').hidden=false
    $('workspace').replaceChildren(...spaces.map(w=>new Option(w.name,w.id)))
    $('workspace').onchange=()=>switchTo(spaces[$('workspace').selectedIndex]).catch(report)
    const hash=globalThis.location?.hash || ''
    const ids=hash.startsWith('#mic=')?hash.slice(5).split('/'):[]
    const invite=ids.length===4 && ids.every(id=>/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(id))
    const space=spaces.find(w=>w.id===(invite?ids[0]:preferred)) || spaces[0]
    // Choose the destination before loading the catalogue. Switching
    // workspaces invalidates the previous account generation and would
    // otherwise display the first session before opening account settings.
    await switchTo(space,hash==='#account')
    if(!demo && typeof refreshTransferCount==='function')void refreshTransferCount()
    if(!demo && typeof pendingLink==='function' && pendingLink() && workspace===space)await reviewInvitation()
    if(invite && workspace===space){
        const session=workspace?.id===ids[0]&&catalog?.sessions.find(s=>s.id===ids[1]+'/'+ids[2])
        if(!session){notice('This microphone invitation is unavailable to this account.');return}
        selected=session
        if(!editor()||session.access?.edit===false||session.access?.audio===false){notice('This invitation requires session recording access.');return}
        tab='Audio'
        renderSessions()
        await draw()
        if(selected===session)await microphone(sessionPath(),ids[3])
    }
}
async function switchTo(space,openAccount=false) {
    if(!demo && typeof turnControls==='function')lastTurn=null
    stopJobCheck()
    microphoneModule?.leave()
    refreshNumber++
    accountNumber++
    generation++
    if(discussion)$('popup').close()
    stopAudio()
    clearTimeout(timer)
    socket?.close()
    socket=null
    workspace=space
    unreadPath=openEntry=null
    selected=catalog=null
    $('filter').value=''
    const toggle=$('choose-session')
    const label=tr('Sessions')
    setActionIcon(toggle,'next',label)
    toggle.append(label)
    sessionPicker(false)
    $('sessions').replaceChildren()
    $('view').replaceChildren()
    tab=openAccount?'Settings':'Home'
    if(!space) return settings()
    $('workspace').value=space.id
    connect()
    await refresh()
}
function connect() {
    const ws = new WebSocket((location.protocol==='https:'?'wss:':'ws:')+'//'+location.host+serverBase()+'/api/v1/events')
    socket=ws
    $('status').textContent='Connecting…'
    ws.onopen=()=>{if(ws===socket)ws.send(JSON.stringify({token:token(),wid:workspace.id}))}
    ws.onmessage=()=>{
        if(ws!==socket)return
        $('status').textContent='Connected'
        clearTimeout(timer)
        timer=setTimeout(()=>refresh().catch(report),200)
    }
    ws.onclose=()=>{
        if(ws!==socket)return
        $('status').textContent='Reconnecting…'
        clearTimeout(timer)
        timer=setTimeout(()=>{if(ws===socket) connect()},3000)
        refresh().catch(report)
    }
}
// A workspace can gain or lose campaigns independently of the open session.
// Include effective grants so Settings also refreshes newly available actions.
function settingsCampaigns(){
    const entries=new Map((catalog?.sessions||[]).map(s=>[s.campaign_id,s.campaign]))
    const grants=new Set(catalog?.owned_campaigns ?? workspace.owned_campaigns ?? [])
    return JSON.stringify([...entries.keys()].sort().map(id=>[id,entries.get(id),campaignRole(id),grants.has(id)]))
}
async function refresh(){
    if(demo)return draw()
    const space=workspace, ticket=++refreshNumber
    let next
    try {next=await request(root()+'/catalog?view=true')} catch(e) {
        if(ticket!==refreshNumber)return
        if(space===workspace){
            generation++
            selected=catalog=null
            $('popup').close()
            $('view').replaceChildren()
            $('sessions').replaceChildren()
            stopAudio()
        }
        throw e
    }
    if(space!==workspace||ticket!==refreshNumber)return
    const playerCampaign=$('draft').querySelector?.('[data-players]')?.dataset.players
    if(playerCampaign && playerCampaign!=='account' &&
        ![...next.sessions,...(next.notebooks||[])].some(row=>row.campaign_id===playerCampaign))$('popup').close()
    const oldCampaigns=tab==='Settings'?settingsCampaigns():null
    const oldRole=effectiveRole()
    const changedRole=next.role && next.role!==space.role
    if(changedRole){
        space.role=next.role
        $('popup').close()
        $('view').replaceChildren()
        stopAudio()
    }
    // A campaign can consist entirely of shared notes for this reader.
    // Use a local navigation ID only. Never request a fabricated session.
    for(const note of next.notebooks||[]) next.sessions.push({
        ...note,id:'notebook/'+note.campaign_id,name:tr('Notebook'),notebook:true,
        access:{revision:note.revision,transcript:false,audio:false,edit:false,copy:false}})
    const firstCatalog=!catalog
    catalog=next
    const old=selected
    selected=catalog.sessions.find(s=>s.id===old?.id)||
        catalog.sessions.find(s=>s.campaign_id===old?.campaign_id)||catalog.sessions[0]
    const changedAccess=!!old && (old.id!==selected?.id ||
        ['revision','audio','transcript','copy','edit'].some(key=>old.access?.[key]!==selected?.access?.[key]))
    if((changedAccess||changedRole) && typeof turnControls==='function')lastTurn=null
    if((changedAccess || (tab==='Jobs' && oldRole!==effectiveRole())) && tab!=='Settings'){
        generation++
        $('popup').close()
        $('view').replaceChildren()
        stopAudio()
    }
    if(old?.campaign_id!==selected?.campaign_id || oldRole!==effectiveRole()){
        unreadPath=null
        if(discussion || materialEditor)$('popup').close()
        if(tab==='Home'||tab==='Materials'||tab==='Knowledge')$('view').replaceChildren()
    }
    renderSessions()
    if(tab==='Collections'){
        const page=$('view').firstElementChild
        if(page?.refreshCollection)await page.refreshCollection()
        else await openCollection()
        return
    }
    if(tab==='Settings'){
        if(firstCatalog || changedRole || oldRole!==effectiveRole() || old?.id!==selected?.id || oldCampaigns!==settingsCampaigns())await settings()
        return
    }
    if(!selected) {
        if(discussion || materialEditor)$('popup').close()
        generation++
        stopAudio()
        $('view').replaceChildren(el('h1','Your library is ready'),workspace.role==='owner'?
            button(tr('New Campaign'),createCampaign,'primary'):el('p','Create a device token in Settings and connect your desktop to publish a campaign.','card'))
    } else if(changedAccess||changedRole||oldRole!==effectiveRole()||old?.id!==selected.id||old?.revision!==selected.revision||tab==='Materials'||tab==='Knowledge'||tab==='Foundry')await draw()
    else if(tab==='Home'){
        const page=$('view').firstElementChild
        if(page?.refreshHome)await page.refreshHome()
        else await draw()
    }
    else if(tab==='Transcript'){
        const page=$('view').firstElementChild
        page?.refreshSearch?.()
        await page?.refreshAnnotations?.()
        await $('popup').reviewWake?.()
    }
    else if(tab==='Jobs'){
        const page=$('view').firstElementChild
        if(page?.refreshJobs)await page.refreshJobs()
        else await draw()
    }
}
function createCampaign(){
    const space=workspace, epoch=accountNumber
    const valid=()=>space===workspace && epoch===accountNumber && space?.role==='owner'
    if(!valid())return
    const add=modal(tr('New Campaign'),tr('Save'),async()=>{
        if(!valid())throw Error('Your workspace changed.')
        const {id}=await request(root()+'/campaigns','POST',{name:name.value.trim()})
        if(!valid()||!name.isConnected)return
        $('popup').close()
        $('filter').value=''
        await refresh()
        // A concurrent socket refresh may have taken over. Never make
        // requests against a guessed session or another workspace.
        if(!valid())return
        const entry=catalog?.sessions.find(s=>s.campaign_id===id)
        if(entry){
            selected=entry
            tab='Materials'
            renderSessions()
            await draw()
        }
    })
    const name=add(tr('Campaign name'))
    Object.assign(name,{required:true,maxLength:160})
    name.focus()
}
function renderSessions(limit=50){
    if(demo)return
    const nav=$('sessions')
    nav.replaceChildren()
    const filter=$('filter').value.trim().toLowerCase()
    if(workspace.role==='owner')nav.append(button('+ '+tr('New Campaign'),createCampaign))
    const groups=new Map()
    for(const s of catalog.sessions){
        if(!(s.name+' '+s.campaign).toLowerCase().includes(filter))continue
        if(!groups.has(s.campaign_id))groups.set(s.campaign_id,[])
        groups.get(s.campaign_id).push(s)
    }
    // Bound initial rendering for busy workspaces. Filtering still scans
    // every session, including groups outside the first page.
    let shown=0
    for(const group of groups.values()){
        if(shown++>=limit){
            nav.append(button(tr('Show more'),()=>renderSessions(limit+50)))
            break
        }
        const home=button(group[0].campaign,()=>{
            selected=group[0]
            tab='Home'
            renderSessions()
            return draw()
        },'campaign-shortcut')
        home.title=tr('Home')+' · '+group[0].campaign
        home.setAttribute('aria-label',home.title)
        nav.append(home)
        for(const s of group){
            const b=button(s.name,()=>{
                sessionPicker(false)
                selected=s
                tab='Transcript'
                renderSessions()
                return draw()
            },s.id===selected?.id?'active':'')
            if(s.id===selected?.id)b.setAttribute('aria-current','true')
            if(s.live)b.append(el('small',tr('Live')))
            nav.append(b)
        }
    }
}
// Keep one session list at both widths. Only a compact transcript can
// collapse it. Refreshing the catalogue must not reset a search in progress.
function sessionPicker(expanded){
    const toggle=$('choose-session')
    toggle.setAttribute('aria-expanded',String(expanded))
    if(expanded)$('filter').focus()
    else if(toggle.offsetWidth && $('session-picker').contains(document.activeElement))toggle.focus()
}
if(!demo){
    $('filter').oninput=()=>{if(catalog)renderSessions()}
    const toggle=$('choose-session')
    toggle.onclick=()=>sessionPicker(toggle.getAttribute('aria-expanded')!=='true')
    $('session-picker').onkeydown=event=>{
        if(event.key!=='Escape'||!toggle.offsetWidth)return
        if(event.target===$('filter') && event.target.value)return
        event.preventDefault()
        sessionPicker(false)
    }
}
function stopAudio(){
    if(playing){playing.pause();URL.revokeObjectURL(playing.src);playing.removeAttribute('src');playing=null}
}
const editorAvailable = !demo && fetch(serverBase()+'/editor/index.html', {method:'HEAD'}).then(r=>r.ok).catch(()=>false)
function sessionViews(access,canEdit){
    const tabs=[]
    if(access?.transcript!==false)tabs.push('Transcript')
    tabs.push('Materials')
    if(access?.audio!==false)tabs.push('Audio')
    if(canEdit && access?.edit!==false && access?.copy!==false && access?.transcript!==false)tabs.push('Jobs')
    return tabs
}
async function draw(focusLine){
    if(demo)return demo.draw(focusLine)
    stopJobCheck()
    if(!selected)return
    const epoch=++generation, path=sessionPath(), access=selected.access
    const views=sessionViews(access,editor())
    views.splice(views.indexOf('Materials')+1,0,'Knowledge')
    if(views.includes('Transcript'))views.splice(views.indexOf('Knowledge')+1,0,'Foundry')
    if(tab!=='Home'&&!views.includes(tab))tab=views[0]
    views.unshift('Home')
    const libraryView=tab==='Materials'||tab==='Knowledge'
    const page=el('div')
    const previous=$('view').querySelector('input[type=search]')
    const preserve=previous && previous.dataset.path===path+tab && !focusLine
    const focused=preserve && previous===document.activeElement
    if(tab==='Transcript')page.className='transcript-screen'
    if(libraryView)page.className='notebook-screen'
    else if(tab!=='Home')page.append(el('p',selected.campaign,'kicker'),el('h1',selected.name))
    const tabs=block(page,'actions section-tabs')
    if(libraryView){
        const choose=button(tr('Campaigns'),()=>{
            const expanded=page.classList.toggle('show-campaigns')
            choose.setAttribute('aria-expanded',expanded)
            if(expanded)$('filter').focus()
        })
        choose.setAttribute('aria-expanded','false')
        choose.setAttribute('aria-controls','sessions')
        tabs.append(choose,el('h2',selected.campaign))
    }
    for(const t of views){
        tabs.append(button(t==='Home'?tr('Home'):t==='Foundry'?tr('Foundry'):t==='Knowledge'?tr('Knowledge'):t==='Materials'?tr('Notebook'):t==='Jobs'?tr('Jobs'):t==='Audio'?tr('Audio'):tr('Transcript'),()=>{tab=t;return draw()},tab===t?'active':''))
    }
    const [cid,sid]=selected.id.split('/')
    const reader=tab!=='Home' && views.includes('Transcript') && access?.copy!==false && await editorAvailable
        ? serverBase()+'/editor/?'+new URLSearchParams({workspace:workspace.id,campaign:cid,session:sid}) : null
    if(reader)tabs.append(link(tr('Open editor'),reader))
    if(epoch!==generation)return
    if(tab!=='Home' && !libraryView && access?.copy===false)tabs.append(el('small',tr('Browser access only')))
    const data=views.includes('Transcript') && !['Home','Jobs','Audio'].includes(tab) && (!libraryView||access?.copy!==false)
        ? await request(path+'?view=true') : {id:null,campaign_id:selected.campaign_id,lines:[],references:[]}
    if(epoch!==generation)return
    if(tab==='Home'){
        $('view').replaceChildren()
        stopAudio()
        await campaignHome(page)
        if(epoch!==generation)return
    }
    if(tab==='Transcript') transcript(page,data,path,focusLine)
    if(tab==='Foundry')await foundryView(page,data)
    if(libraryView)await materials(page,data)
    if(tab==='Audio')await recordings(page,path)
    if(tab==='Jobs')await jobs(page,path,Number(selected.revision),access,reader)
    if(epoch===generation){
        stopAudio()
        const search=page.querySelector('input[type=search]')
        if(search)search.dataset.path=path+tab
        if(search && preserve && previous.value){
            search.value=previous.value
            search.dispatchEvent(new Event('input'))
        }
        $('view').replaceChildren(page)
        if(search && focused)search.focus({preventScroll:true})
        if(focusLine){
            const row=$('line-'+focusLine)
            if(!row) throw Error('This source has been removed.')
            row.scrollIntoView({block:'center'})
        }
        notice('')
    }
}
function transcript(page,data,path,focusLine){
    if(!demo && typeof campaignSearch==='function')campaignSearch(page)
    const search=el('input')
    search.placeholder=tr('Find dialogue, speakers or actors')
    search.type='search'
    search.setAttribute('aria-label',search.placeholder)
    const list=el('div')
    page.append(search)
    if(!demo&&typeof intelligenceButton==='function')intelligenceButton(page,data,path)
    const cascade=!demo&&typeof turnControls==='function'&&Number.isInteger(data.version)&&turnControls(page,data,path)
    const timed=line=>Number.isSafeInteger(line.recording_offset_ms)&&line.recording_offset_ms>=0
    const available=!demo && selected?.access?.audio!==false && data.lines.some(timed)
    const audio=el('audio')
    if(available){
        audio.hidden=true
        const bar=playbackBar(audio,tr)
        bar.classList.add('transcript-player')
        page.append(bar)
    }
    page.append(list)
    let ticket=0, tracks
    async function jump(line){
        const attempt=++ticket, current=()=>ticket===attempt && audio.isConnected && path===sessionPath()
        // Listing and listening are explicit actions. Never guess a time from the wall clock.
        tracks??=request(path+'/audio').catch(error=>{tracks=null;throw error})
        const options=await tracks
        if(!current())return
        const source={Microphone:'microphone',microphone:'microphone',Discord:'speaker',speaker:'speaker'}[line.source]
        const match=options.find(t=>t.track===source)??options.find(t=>t.track==='mixed')
        if(!match)throw Error(tr('No audio recording is available for this entry.'))
        const route=path+'/audio/'+encodeURIComponent(match.track)
        const src=serverBase()+'/api/v1'+route+'?upload_id='+encodeURIComponent(match.upload_id)
        if(playing!==audio || audio.error || audio.getAttribute('src')!==src){
            await request(route+'/listen','POST')
            if(!current())return
            stopAudio()
            playing=audio
            audio.hidden=false
            audio.src=src
        }
        audio.currentTime=line.recording_offset_ms/1000
        await audio.play()
    }
    const annotations=!demo && data.version && typeof sessionAnnotations==='function'?
        sessionAnnotations(page,search,data,path):null
    let visible=focusLine ? Math.max(100, data.lines.findIndex(l=>l.id===focusLine)+1) : 100
    function render(){
        const q=search.value.toLowerCase()
        list.replaceChildren()
        let n=0
        for(const l of data.lines){
            if(![l.text,l.speaker,l.actor,l.tag].join(' ').toLowerCase().includes(q))continue
            if(++n>visible){
                const more=button(tr('Show more'),()=>{visible+=100;render()})
                more.dataset.more='true'
                list.append(more)
                break
            }
            if(demo&&l.marker)list.append(el('h3',l.marker))
            const row=el('article')
            row.id='line-'+l.id
            if(l.foundry===true||l.source==='Foundry')row.className='roll'
            const head=block(row)
            if(available && timed(l)){
                const cue=button('▶ '+l.time,()=>jump(l),'cue')
                cue.title=tr('Play recording')
                cue.setAttribute('aria-label',cue.title+' · '+l.time)
                head.append(cue)
            }
            head.append(el('strong',[l.speaker,l.actor].filter(Boolean).join(' · ')),el('small',(available && timed(l)?'':l.time+' · ')+(l.foundry===true||l.source==='Foundry'?tr('Foundry VTT'):l.tag)))
            const editable=editor()&&selected.access?.edit!==false&&!l.foundry&&l.source!=='Foundry'
            if(editable){
                head.append(actionIcon('edit',tr('Edit'),()=>editLine(l,path,data.version)))
                if(cascade)head.append(cascade(l))
                if(l.text.trim())head.append(actionIcon('highlight',tr('Highlight'),()=>highlight(l,path,data.version)))
            }
            annotations?.(head,l)
            if(effectiveRole()!=='viewer' && selected.access?.copy!==false)head.append(actionIcon('note',tr('Add note'),()=>materialForm(data,undefined,l)))
            row.append(el('p',l.text))
            for(const note of l.notes){
                const line=block(row)
                line.append(el('mark',note.text),el('small',swatch(note.colour)))
                if(demo&&note.note)line.append(el('small',note.note))
                if(editable)line.append(actionIcon('edit',tr('Edit highlight'),()=>highlight(l,path,data.version,note)))
                if(effectiveRole()!=='viewer' && selected.access?.copy!==false)line.append(actionIcon('note',tr('Note from highlight'),()=>
                    materialForm(data,undefined,l,{title:'Highlight · '+l.time,text:note.text})))
            }
            list.append(row)
        }
        if(!n)list.append(el('p',tr('No matching lines.'),'card'))
    }
    search.oninput=()=>{visible=100;render()}
    render()
}
const swatch = n => n ? 'Swatch '+n : 'Theme'
function highlight(line,path,version,existing){
    async function save(notes){
        await request(path+'/edit','POST',{base:version,operation_id:uid(),changes:[{id:line.id,notes}]})
        await refresh()
    }
    const add=modal(existing?tr('Edit shared highlight'):tr('Highlight this line'),tr('Save highlight'),async()=>{
        const item={...existing,id:existing?.id||uid(),text:text.value.trim(),colour:Number(colour.value)}
        if(!item.text)throw Error('Enter highlight text.')
        await save(existing ? line.notes.map(n=>n===existing?item:n) : [...line.notes,item])
    })
    const text=add(tr('Highlight visible to session readers'),existing?.text||line.text,'textarea')
    text.required=true
    const options=Array.from({length:11},(_,n)=>[swatch(n),String(n)])
    const colour=add(tr('Sticky note colour'),existing?.colour||0,'select',options)
    if(existing)$('draft').append(button(tr('Remove highlight'),async()=>{
        if(await ask(tr('Remove this shared highlight?'))){
            await save(line.notes.filter(n=>n!==existing))
            $('popup').close()
        }
    }))
}
function editLine(line,path,version){
    const add=modal(tr('Edit transcript'),tr('Save changes'),async()=>{
        await request(path+'/edit','POST',{base:version,operation_id:uid(),changes:[{id:line.id,speaker:speaker.value,actor:actor.value||null,text:text.value,tag:tag.value}]})
        await refresh()
    })
    const speaker=add(tr('Speaker'),line.speaker)
    const actor=add(tr('Actor'),line.actor)
    const tag=add(tr('Tag'),line.tag,'select',['ic','ooc','narration','rules','table','unclassified'])
    const text=add(tr('Dialogue'),line.text,'textarea')
}

async function materials(page,data) {
    const path=materialsPath()
    const epoch=generation
    const scope=localScope()
    const items=[...await request(path)]
    if(epoch!==generation)return
    const knowledge=tab==='Knowledge' && !demo
    if(!knowledge && selected.access?.copy!==false)items.unshift(...await privateNotes(scope).catch(()=>[]))
    if(epoch!==generation)return
    if(materialEditor && $('popup').open){
        const edit=materialEditor
        const current=items.find(m=>m.id===edit.id)
        if(path!==edit.path || edit.role!==effectiveRole() ||
            (edit.id && (!current || current.author!==(edit.author??workspace.user_id)))){
            $('popup').close()
            notice('Your access to this entry changed.')
        } else if(edit.onRefresh){
            edit.onRefresh(current)
        }
    }
    if(discussion && $('popup').open){
        const current=items.find(item=>item.id===discussion.id)
        if(path!==discussion.path || !current){
            $('popup').close()
            notice('This material is no longer available.')
        } else if(current.version!==discussion.version){
            discussion.stale()
        } else {
            discussion.refresh()
        }
    }
    if(effectiveRole()!=='viewer'){
        const create=block(page.querySelector('.section-tabs'),'actions notebook-actions')
        create.append(button(knowledge?tr('New entry'):tr('New material'),()=>materialForm(data), 'primary'))
        if(data.references.length)create.append(button(tr('Note from reference'),()=>referenceNote(data)))
    }
    if(!items.length&&!knowledge)page.append(el('p',tr('Add a personal note, share a handout or link a claim to the line where you heard it.'),'card'))
    const filter=el('input')
    filter.type='search'
    filter.placeholder=tr('Search notebook')
    filter.setAttribute('aria-label',filter.placeholder)
    if(!items.length&&!knowledge)return
    const reader=block(page,'notebook')
    const sidebar=block(reader,'note-index')
    const detail=block(reader,'note-page')
    const unread=items.reduce((sum,m)=>sum+(m.unread||0),0)
    if(!unread)unreadPath=null
    const inbox=button('Unread · '+unread,()=>{
        unreadPath=unreadPath===path?null:path
        filter.oninput()
    })
    sidebar.append(filter,inbox)
    const panel=knowledge?knowledgePanels(reader,filter,inbox):null
    const cards=[]
    for(const item of items){
        const tab=button(item.title,()=>show(item))
        tab.append(el('small',[item.kind,item.local?tr('Private on this device'):item.visibility,item.unread&&item.unread+' unread',item.pending_edits&&item.pending_edits+' pending'].filter(Boolean).join(' · ')))
        sidebar.append(tab)
        cards.push([tab,[item.kind,item.category,item.title,item.text,item.status,item.visibility,item.event_date,item.event_end,item.progress,...(item.tags||[]),...(item.images||[]).map(image=>image.alt)].join(' ').toLowerCase(),item])
    }
    function show(item){
        openEntry={path,id:item.id}
        for(const [tab,,entry] of cards)tab.setAttribute('aria-pressed',String(entry===item))
        const card=el('article')
        detail.replaceChildren(card)
        card.append(el('p',[item.kind,item.category,item.local?tr('Private on this device'):item.visibility,item.status].filter(Boolean).join(' · '),'kicker'),el('h1',item.title))
        if(!demo && (item.event_date||item.progress)){
            card.append(el('p',[storyRange(item),questStages()[item.progress]].filter(Boolean).join(' · '),'note-tags'))
        }
        if(item.alerts?.length){
            const alerts=block(card,'actions')
            alerts.append(el('small',item.unread+' unread'))
            for(const alert of item.alerts){
                const label=(alert.mention?'@You':'Comment')+' #'+alert.seq
                alerts.append(button(label,()=>openDiscussion(path,item,alert)))
            }
        }
        const visible=()=>epoch===generation && selected && path===materialsPath() && detail.contains(card)
        if(item.has_image)card.append(picture(path,item,null,visible))
        card.append(noteProse(item.text,item.images,entry=>picture(path,item,entry,visible)))
        if(item.tags?.length)card.append(el('p',item.tags.map(t=>'#'+t).join('   '),'note-tags'))
        for(const secret of item.secrets||[]){
            const box=block(card,'note-secret')
            const head=block(box)
            head.append(el('strong',tr('Secret block')),el('small',secret.revealed?tr('Visible to readers'):tr('Hidden from players')))
            if(!item.local && effectiveRole()==='gm' && item.author===workspace.user_id){
                const label=secret.revealed?tr('Hide'):tr('Reveal')
                const toggle=actionIcon(secret.revealed?'eye':'eye-closed',label,async()=>{
                    if(!await ask(secret.revealed?tr('Hide this block again? Readers may have already saved a copy.'):tr('Reveal this block to everyone who can read the note?')))return
                    if(!visible()||effectiveRole()!=='gm'||item.author!==workspace.user_id)return
                    await request(path+'/'+item.id+'/secrets/'+secret.id,'PUT',{base:item.version,revealed:!secret.revealed})
                    await draw()
                })
                toggle.setAttribute('aria-label',label+' · '+tr('Secret block'))
                head.append(toggle)
            }
            box.append(el('p',secret.text))
        }
        for(const [label,others] of [
            [tr('Related'),items.filter(o=>item.related?.includes(o.id))],
            [tr('Backlinks'),items.filter(o=>o.related?.includes(item.id))]
        ]){
            if(!others.length)continue
            const row=block(card,'actions')
            row.append(el('small',label))
            for(const other of others)row.append(button('↗ '+other.title,()=>{filter.value=''; unreadPath=null; filter.oninput(); show(other)}))
        }
        const actions=block(card,'actions')
        if(item.local){
            actions.append(actionIcon('edit',tr('Edit'),()=>materialForm(data,item)),actionIcon('delete',tr('Remove'),async()=>{
                if(!await ask(tr('Remove this private note from this browser?')) || !visible())return
                await privateNotes(scope,{id:item.id,base:item.version})
                if(visible())await draw()
            }))
            return
        }
        actions.append(button(tr('Discussion'),()=>openDiscussion(path,item)))
        if(!demo && effectiveRole()!=='viewer'){
            actions.append(button(item.author===workspace.user_id?tr('Review & history'):tr('Suggest changes'),()=>materialReview(path,item)))
        }
        if(item.kind==='knowledge' && effectiveRole()!=='viewer'){
            actions.append(button(tr('Note from knowledge'),()=>materialForm(data,undefined,undefined,
                {title:item.title,text:item.text})))
        }
        if(item.session){
            const jump=async line=>{
                const session=catalog.sessions.find(s=>s.id===data.campaign_id+'/'+item.session)
                if(!visible()||!session||session.access?.transcript===false||session.access?.copy===false||
                    (item.citations&&String(item.source_version)!==String(session.revision)))
                    throw Error(tr('This entry changed. Review the current version.'))
                selected=session
                tab='Transcript'
                renderSessions()
                await draw(line)
            }
            if(item.citations?.length){
                const group=el('details')
                group.append(el('summary',tr('Source transcript')+' · '+item.citations.length))
                const sources=block(group,'actions')
                item.citations.forEach(({line,time},i)=>{
                    const label='['+(i+1)+'] '+time
                    const cue=button(label,()=>jump(line),line===item.line?'active':'')
                    cue.title=tr('Source transcript')+' · '+label
                    sources.append(cue)
                })
                actions.append(group)
            }else actions.append(button('Source · '+item.time,()=>jump(item.line)))
        }
        if(item.author===workspace.user_id&&effectiveRole()!=='viewer'){
            if(item.visibility!=='private')actions.append(button(tr('Stop sharing'),async()=>{
                if(await ask('Make this material private again? This clears all comments and reactions.')){
                    await request(path+'/'+item.id+'/unshare','PUT',{base:item.version})
                    await draw()
                }
            }))
            actions.append(actionIcon('edit',tr('Edit'),()=>materialForm(data,item)),actionIcon('delete',tr('Remove'),async()=>{
                if(await ask('Remove this material, its comments and reactions for everyone who can see it?')){
                    await request(path+'/'+item.id+'?base='+item.version,'DELETE')
                    await draw()
                }
            }))
        }
    }
    filter.oninput=()=>{
        const q=filter.value.trim().toLowerCase()
        inbox.setAttribute('aria-pressed',String(unreadPath===path))
        for(const [tab,index,item] of cards)tab.hidden=!index.includes(q) || (unreadPath===path && !item.unread)
        const matches=cards.filter(([tab])=>!tab.hidden)
        if(panel?.(matches.map(([,,item])=>item)))return
        if(!matches.length)detail.replaceChildren(el('p',tr('No matching materials.')))
        else show((matches.find(([,,m])=>openEntry?.path===path && m.id===openEntry.id)||matches[0])[2])
    }
    filter.oninput()
}
function referenceNote(data){
    const add=modal(tr('Note from reference'),'Continue',()=>{
        const ref=data.references[Number(source.value)]
        const title=article.value || ref.name
        return materialForm(data,undefined,undefined,{title,text:article.value?ref.name+' · '+title:title})
            .then(()=>false)
    })
    const source=add(tr('Reference'),'0','select',data.references.map((r,i)=>[r.name,String(i)]))
    const article=add('Article title','','select')
    source.onchange=()=>{
        article.replaceChildren(new Option('Whole reference',''))
        for(const title of data.references[Number(source.value)].articles)article.add(new Option(title,title))
    }
    source.onchange()
}
const emojis=['👍','❤️','😂','😮','😢','🎉','👀','🔥']
const commentPage=seq=>Math.floor((Math.max(1,seq)-1)/50)*50
function audienceChanged(item,visibility,recipients) {
    return !!item && (item.visibility!==visibility || item.recipients.length!==recipients.length ||
        recipients.some(id=>!item.recipients.includes(id)))
}
function openDiscussion(path,item,target){
    if(!selected || path!==materialsPath())return
    const endpoint=path+'/'+item.id+'/discussion'
    const emojiPath=root()+'/campaigns/'+selected.campaign_id+'/emojis'
    let picker
    const base=item.version
    const canWrite=effectiveRole()!=='viewer'
    const popup=$('popup'), form=$('draft')
    const valid=()=>discussion===session && popup.open && !!selected && path===materialsPath()
    let after=commentPage(target?.seq||1), ticket=0, sending=false, stale=false, parent=null, retry, recipient=null
    const session={id:item.id,path,version:base,refresh:()=>load(after),stale:()=>{
        stale=true
        picker?.close()
        ticket++
        follow.replaceChildren()
        mention.replaceChildren()
        reactions.replaceChildren()
        comments.replaceChildren()
        pager.replaceChildren()
        submit.disabled=true
        $('problem').textContent='This material changed. Copy any draft, then reopen Discussion to check the new audience.'
    }}
    discussion=session
    $('heading').textContent=item.title
    $('problem').textContent=''
    form.replaceChildren(el('p','Discussion · '+item.visibility,'muted'))
    const follow=block(form,'actions')
    const reactions=block(form,'actions')
    const comments=block(form,'comments')
    const pager=block(form)
    const reply=block(form)
    const field=el('textarea'), submit=el('button',tr('Post comment'),'primary')
    const mention=el('select')
    mention.setAttribute('aria-label','Mention a campaign member')
    mention.onchange=()=>{recipient=mention.value||null}
    if(canWrite){
        const label=el('label','Add a comment')
        field.required=true
        field.maxLength=4096
        label.append(field)
        let shift=false
        try {shift=globalThis.localStorage?.getItem('pwq.shiftSubmits')==='1'} catch {}
        const chord=el('select')
        chord.setAttribute('aria-label',tr('Post comment'))
        chord.append(el('option',tr('Enter submits · Shift+Enter adds a newline')),
            el('option',tr('Shift+Enter submits · Enter adds a newline')))
        chord.selectedIndex=Number(shift)
        chord.onchange=()=>{
            shift=chord.selectedIndex===1
            try {globalThis.localStorage?.setItem('pwq.shiftSubmits',shift?'1':'0')} catch {}
        }
        field.onkeydown=e=>{
            if(e.key!=='Enter' || e.isComposing || e.keyCode===229 || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey!==shift)return
            e.preventDefault()
            if(!e.repeat && !stale && !sending)form.requestSubmit(submit)
        }
        form.append(label)
        block(form,'comment-actions').append(mention,chord,submit)
    }
    function setParent(comment){
        parent=comment?.id || null
        reply.replaceChildren()
        if(comment)reply.append(el('small','Replying to #'+comment.seq),button('Cancel reply',()=>setParent(null)))
        field.focus()
    }
    async function write(route,body,posted=false){
        if(!valid() || sending || stale)return
        sending=true
        field.readOnly=submit.disabled=mention.disabled=true
        $('problem').textContent=''
        try {
            await request(endpoint+route,'PUT',{base,...body})
            if(!valid() || stale)return
            if(posted){
                mention.value=''
                recipient=null
                field.value=''
                retry=null
                setParent(null)
            }
            await load(after,posted)
        } catch(e) {
            if(valid())report(e)
        } finally {
            sending=field.readOnly=false
            submit.disabled=mention.disabled=stale
        }
    }
    form.onsubmit=e=>{
        e.preventDefault()
        if(!canWrite)return
        const text=field.value.trim()
        if(!text || new TextEncoder().encode(text).length>4096){
            $('problem').textContent='Enter a comment up to 4,096 UTF-8 bytes.'
            return
        }
        if(recipient && recipient!==mention.value){
            $('problem').textContent='Check the mentioned member before posting.'
            return
        }
        if(retry?.text!==text || retry.parent!==parent || retry.recipient!==recipient)retry={id:uid(),text,parent,recipient}
        return write('/comments/'+retry.id,{text,reply_to:parent,mention:recipient},true)
    }
    async function load(cursor,latest=false,focus=null){
        if(!valid() || stale)return
        const epoch=++ticket
        try {
            const members=request(root()+'/members?campaign_id='+selected.campaign_id).then(rows=>new Map(rows.map(m=>[m.user_id,m.name])))
            const [data,names]=await Promise.all([request(endpoint+'?base='+base+'&after='+cursor),members])
            if(!valid() || epoch!==ticket)return
            if(latest && commentPage(data.total)!==cursor)return load(commentPage(data.total),false,data.total)
            after=cursor
            if(target){
                if(!data.comments.some(c=>c.seq===target.seq && c.id===target.id))throw Error('This comment is no longer available.')
                focus=target.seq
                target=null
            }
            if(canWrite){
                const empty=el('option','Mention someone (optional)')
                empty.value=''
                mention.replaceChildren(empty)
                for(const [id,name] of names){
                    if(id===workspace.user_id)continue
                    const option=el('option','@'+name)
                    option.value=id
                    mention.append(option)
                }
                if(recipient && !names.has(recipient)){
                    const unavailable=el('option','Mention unavailable · choose again')
                    unavailable.value='unavailable'
                    unavailable.disabled=true
                    mention.append(unavailable)
                    mention.value=unavailable.value
                } else mention.value=recipient||''
            }
            follow.replaceChildren(button(data.following?'Unfollow':'Follow discussion',()=>
                write('/preferences',{following:!data.following})))
            const last=data.comments.at(-1)
            if(last && data.comments.some(c=>c.unread)){
                follow.append(button('Mark read through #'+last.seq,()=>write('/preferences',{through:last.id})))
            }
            const totals=[...data.reactions,...(data.extra_reactions||[])]
            const needsImages=[...totals,...data.comments.flatMap(c=>c.reactions||[])].some(r=>r.emoji.startsWith(':'))
            const images=needsImages ? await request(emojiPath) : []
            if(!valid() || epoch!==ticket)return
            function renderReactions(host,counts,comment_id){
                host.className='reaction-row'
                const select=emoji=>write('/reactions',{emoji,active:!counts.find(r=>r.emoji===emoji)?.mine,
                    ...(comment_id?{comment_id}:{})})
                const choices=new Set([...(comment_id?[]:emojis),...counts.map(r=>r.emoji)])
                for(const emoji of choices){
                    const reaction=counts.find(r=>r.emoji===emoji)
                    if(!reaction && !canWrite)continue
                    const active=!!reaction?.mine
                    const b=button(reaction?emoji+' '+reaction.count:emoji,()=>select(emoji),active?'active':'')
                    const image=images.find(i=>':'+i.name+':'===emoji)
                    if(image && reaction)b.replaceChildren(emojiImage(emoji,image.png),String(reaction.count))
                    b.disabled=!canWrite
                    b.setAttribute('aria-pressed',String(active))
                    b.title=(active?'Remove reaction ':'React with ')+emoji
                    host.append(b)
                }
                if(canWrite){
                    const add=button('',()=>{
                        if(valid() && !stale && !sending && !picker?.open)
                            picker=emojiPicker(popup,emojiPath,()=>valid() && !stale,select,()=>load(after))
                    })
                    if(typeof pwqIcons!=='undefined')add.append(appIcon(0))
                    add.title=tr('Add reaction')
                    add.setAttribute('aria-label',add.title+(comment_id?' · #'+data.comments.find(c=>c.id===comment_id).seq:''))
                    host.append(add)
                }
            }
            reactions.replaceChildren()
            renderReactions(reactions,totals)
            const position=comments.scrollTop
            comments.replaceChildren()
            if(!data.total)comments.append(el('p','No comments yet.','muted'))
            for(const c of data.comments){
                const row=el('article')
                const top=block(row)
                top.append(el('small','#'+c.seq+' · '+(names.get(c.author)||'Former member')+' · '+new Date(c.created_at).toLocaleString()))
                if(c.unread)top.append(el('strong',c.mentioned?'@You':'Unread','kicker'))
                if(canWrite)top.append(button(tr('Reply'),()=>setParent(c)))
                if(c.reply_to_seq)row.append(button('In reply to #'+c.reply_to_seq,()=>load(commentPage(c.reply_to_seq),false,c.reply_to_seq)))
                row.append(el('p',c.text))
                renderReactions(block(row),c.reactions||[],c.id)
                comments.append(row)
                if(c.seq===focus || latest && c.seq===data.total){
                    row.tabIndex=-1
                    row.focus()
                }
            }
            if(!focus && !latest)comments.scrollTop=position
            pager.replaceChildren(el('small',data.total===1?'1 comment':data.total+' comments'))
            if(cursor)pager.append(actionIcon('previous',tr('Previous'),()=>load(cursor-50,false,cursor-49)))
            if(data.more)pager.append(actionIcon('next',tr('Next'),()=>load(cursor+50,false,cursor+51)),
                button(tr('Latest'),()=>load(commentPage(data.total),false,data.total)))
        } catch(e) {
            if(valid() && epoch===ticket){
                follow.replaceChildren()
                mention.replaceChildren()
                comments.replaceChildren()
                reactions.replaceChildren()
                pager.replaceChildren(button(tr('Retry'),()=>load(cursor)))
                report(e)
            }
        }
    }
    popup.showModal()
    return load(after)
}
async function materialForm(data,item,line,copy){
    const evidence=tab==='Foundry'&&!!line
    const path=materialsPath()
    if(data.campaign_id!==selected.campaign_id)return
    const account=accountNumber, previous=$('draft').onsubmit, wasOpen=$('popup').open
    const scope=localScope()
    const [members,entries,preferences,policy]=await Promise.all([request(root()+'/members?campaign_id='+data.campaign_id), request(path),
        item||demo?null:request('/account/settings'),
        item||demo?null:request('/collections/defaults?'+new URLSearchParams({workspace:workspace.id,campaign:data.campaign_id}))])
    if(account!==accountNumber || !selected || path!==materialsPath() ||
        previous!==$('draft').onsubmit || wasOpen!==$('popup').open)return
    if(item && !item.local && !entries.some(entry=>entry.id===item.id && entry.author===workspace.user_id && entry.version===item.version))
        throw Error('This entry changed. Reload the Notebook.')
    const add=modal(item?'Edit material':'New material','Save material',async()=>{
        if(!editing.tools.editing())return false
        const home=destination.home
        const selectedIds=[...people.querySelectorAll('input:checked')].map(box=>box.value)
        const quote=source.value
        const recipients=audience.value==='selected'?selectedIds:[]
        if(!valid() || editing.saved || editing.stale)throw Error('This entry changed. Copy your draft and reopen it.')
        if(!home && audience.value==='selected'&&!recipients.length)throw Error('Select at least one member.')
        const id=item?.id||editing.idForCreate
        const draft={
            title:title.value,text:text.value,kind:kind.value,visibility:audience.value,base:item?.version||0,
            recipients,status:status.value,category:kind.value==='knowledge'?category.value:undefined,
            source_version:quote ? (quote===item?.line && item.session!==data.id ? item.source_version : data.version) : undefined,
            session:quote?(quote===item?.line?item.session:data.id):null,line:quote||null
        }
        if(demo)draft.event_date=eventDate.value||null
        else if(kind.value==='knowledge'){
            draft.event_date=eventDate.value||null
            draft.event_end=eventEnd.value||null
            if(category.value==='Quest')draft.progress=progress.value
        }
        const revision=editing.revision
        const extra=await notebook.value()
        if(!valid() || editing.stale || editing.revision!==revision)throw Error('Check the latest draft and audience before saving.')
        if(home){
            if(selected.access?.copy===false || scope!==localScope())throw Error(tr('Read only'))
            const png=extra.png??item?.png
            const images=(extra.images||[]).map(i=>({...i,png:i.png??item?.images?.find(old=>old.id===i.id)?.png}))
            const saved={...draft,...extra,id,local:true,png,images,has_image:!!png,author:workspace.user_id,
                visibility:'private',recipients:[],version:draft.base+1}
            await privateNotes(scope,{id,base:draft.base,item:saved})
            if(!valid())return false
            editing.saved=true
            openEntry={path,id}
            tab='Materials'
            await draw()
            return
        }
        if(inherit?.checked)draft.inherit_epoch=policy.version
        const changed=audienceChanged(item,draft.visibility,recipients)
        const cover=extra.png===undefined?item?.has_image:!!extra.png
        const count=(extra.images?.length||0)+Number(!!cover)
        if(changed || (draft.visibility!=='private' && (!item || extra.png || extra.images?.some(i=>i.png)))){
            const target=recipients.length?[...people.querySelectorAll('input:checked')].map(b=>b.parentNode.textContent).join(', '):audience.selectedOptions[0].text
            const warning=['Save for '+target+'?']
            if(count)warning.push('Every reader can see all attached images ('+count+'), including images without markers.')
            if(changed)warning.push('Changing the audience clears all comments and reactions.')
            if(!await ask(warning.join('\n\n')))return false
            if(!valid() || editing.stale || editing.revision!==revision)throw Error('Check the latest draft and audience before saving.')
        }
        const fields=Array.from($('draft').children)
        for(const field of fields)field.inert=true
        try{
            // Never let an older server silently discard the illustrations.
            await request(path+'/'+id+(extra.images?.length?'/illustrated':''),'PUT',{...draft,...extra})
        }finally{
            for(const field of fields)field.inert=false
        }
        if(!valid())return false
        editing.saved=true
        openEntry={path,id}
        if(evidence)tab='Knowledge'
        if(tab==='Knowledge')campaignViewState().mode='journal'
        else tab='Materials'
        await draw()
    })
    const editing=materialEditor={path,id:item?.id,idForCreate:uid(),role:effectiveRole(),revision:0,
        onRefresh(current){
            if(!editing.saved && item && current?.version!==item.version){
                editing.stale=true
                $('problem').textContent='This entry changed. Copy your draft and reopen it.'
            }
        }}
    const valid=()=>accountNumber===account && selected && path===materialsPath() && materialEditor===editing && $('popup').open && effectiveRole()===editing.role
    const kinds=['note','knowledge']
    if(editor())kinds.push('handout')
    const kind=add(tr('Type'),item?.kind||(evidence||tab==='Knowledge'&&!copy?'knowledge':'note'),'select',kinds)
    kind.disabled=!!item||evidence
    const title=add(tr('Title'),item?.title??copy?.title)
    const text=add(tr('Text'),item?.text??copy?.text,'textarea')
    const notebook=noteFields(item,text,entries,path,valid)
    watchDraft(editing,notebook.tools)
    title.focus()
    if(copy)title.parentElement.before(el('p','This is an independent copy. Check its contents before sharing.','muted'))
    title.required=text.required=true
    const statuses=['unverified','theory','statement','contradiction']
    if(editor())statuses.push('confirmed')
    const status=add('Claim status',item?.status||'unverified','select',statuses)
    const category=add(tr('Category'),item?.category||(evidence?'Event':'Lore'),'select',
        ['Session','Character','Monster','Lore','Location','Faction','Item','Quest',['Timeline','Event']])
    const eventDate=add(tr('Event date'),item?.event_date||'')
    eventDate.type='date'
    const eventEnd=demo?null:add(tr('End date (YYYY-MM-DD, optional)'),item?.event_end||'')
    const progress=demo?null:add(tr('Progress'),item?.progress||'open','select',
        Object.entries(questStages()).map(([value,label])=>[label,value]))
    function storyFields(){
        if(demo)return
        const knowledge=kind.value==='knowledge'
        eventDate.parentElement.hidden=eventEnd.parentElement.hidden=!knowledge
        eventDate.disabled=eventEnd.disabled=!knowledge
        progress.parentElement.hidden=!(knowledge&&category.value==='Quest')
        eventEnd.min=eventDate.value
        eventDate.required=knowledge&&!!eventEnd.value
    }
    if(!demo){
        eventEnd.type='date'
        category.onchange=eventDate.oninput=eventEnd.oninput=storyFields
    }
    const options=[['No source',''],...data.lines.map(l=>[l.time+' · '+l.speaker+' · '+l.text.slice(0,55),l.id])]
    if(item?.line&&item.session!==data.id)options.push(['Original source · '+item.time,item.line])
    const source=add(tr('Source transcript'),item?.line||line?.id||'','select',options)
    if(evidence)source.disabled=true
    kind.onchange=()=>{
        storyFields()
        const knowledge=kind.value==='knowledge'
        notebook.tools.editing()
        notebook.setKnowledge(knowledge)
        status.parentElement.hidden=category.parentElement.hidden=!knowledge
    }
    kind.onchange()
    const choices=sharingOptions(effectiveRole()==='gm')
    const audience=add(tr('Who can read this?'),item?.visibility||preferences?.default_visibility||'private','select',choices)
    const people=el('fieldset')
    people.append(el('legend',tr('Selected members')))
    for(const m of members.filter(m=>m.user_id!==workspace.user_id&&(!m.campaign_id||m.campaign_id===data.campaign_id))){
        const label=el('label',m.name)
        const box=el('input')
        box.type='checkbox'
        box.value=m.user_id
        box.checked=item?.recipients.includes(m.user_id)||false
        label.prepend(box)
        people.append(label)
    }
    const destination=noteDestination(item,audience,people,selected.access?.copy!==false)
    const inherit=policy?.visibility?add(tr('Inherit permissions')):null
    if(inherit){
        inherit.type='checkbox'
        inherit.checked=policy.version>0 || !preferences?.default_visibility || preferences.default_visibility==='private'
        const apply=()=>{
            if(inherit.checked)audience.value=policy.visibility
            audience.disabled=inherit.checked
            audience.onchange()
        }
        inherit.onchange=apply
        apply()
        audience.parentElement.after(inherit.parentElement)
        if(policy.clone)inherit.parentElement.append(el('small',tr('Cloning allowed')))
    }
}
async function recordings(page,path){
    const tracks=await request(path+'/audio')
    if(!tracks.length)page.append(el('p','No recordings are available to you for this session.','muted'))
    if(editor() && selected?.access?.edit!==false){
        page.append(button(tr('Microphone room'),()=>microphone(path)))
        const form=block(page,'card')
        form.append(el('strong','Share a recording with this campaign'))
        const file=el('input'),name=el('input'),progress=el('p')
        file.type='file'
        file.accept='audio/*'
        name.placeholder='Track name, e.g. microphone'
        const send=button('Upload',async()=>{
            const audio=file.files[0], track=name.value.trim()
            if(!audio||!audio.size||!/^[a-zA-Z0-9_-]{1,80}$/.test(track))throw Error('Choose audio and a track name using letters, digits, underscores or hyphens.')
            const previous=tracks.find(t=>t.track===track)
            if(previous&&!await ask('Replace this track?'))return
            const type=audio.type.replace('x-wav','wav').replace('x-aiff','aiff')
            const upload=uid()
            send.disabled=true
            try{
                for(let start=0;start<audio.size;){
                    const end=Math.min(audio.size,start+4*1024*1024)
                    const reply=await request(path+'/audio/'+track,'PUT',audio.slice(start,end),{headers:{
                        ...(previous?{'If-Match':'"'+previous.upload_id+'"'}:{'If-None-Match':'*'}),
                        'Content-Range':'bytes '+start+'-'+(end-1)+'/'+audio.size,
                        'Upload-Id':upload,'Content-Type':type}})
                    if(reply.offset!==end)throw Error('Server rejected upload offset.')
                    start=end
                    progress.textContent=Math.round(100*end/audio.size)+'%'
                }
                await draw()
            } finally{send.disabled=false}
        },'primary')
        form.append(name,file,send,progress)
    }
    const audio=el('audio')
    if(selected?.access?.copy===false)audio.setAttribute('controlslist','nodownload')
    if(tracks.length)page.append(playbackBar(audio,tr))
    let ticket=0
    for(const t of tracks){
        const row=block(page,'row card')
        row.append(el('strong',t.track),el('small',(t.size/1048576).toFixed(1)+' MB'),button(tr('Play'),async()=>{
            const attempt=++ticket, url=path+'/audio/'+encodeURIComponent(t.track)
            await request(url+'/listen','POST')
            if(!audio.isConnected || ticket!==attempt)return
            stopAudio()
            playing=audio
            audio.src=serverBase()+'/api/v1'+url+'?upload_id='+encodeURIComponent(t.upload_id)
            await audio.play()
        }))
    }
}
function taskLabel(kind){
    switch(kind){
    case 'whisper': return 'Whisper'
    case 'rewhisper': return tr('Rewhisper')
    case 'llm': return tr('Language model')
    default: return kind
    }
}
function trackLabel(track){
    switch(track){
    case 'microphone': return tr('Microphone')
    case 'speaker': return tr('Speaker audio')
    case 'mixed': return tr('Mixed recording')
    default: return track
    }
}
function jobLabel(value){
    switch(value){
    case 'queued': return tr('Queued')
    case 'running': return tr('Running')
    case 'completed': return tr('Completed')
    case 'cancelled': return tr('Cancelled')
    case 'failed': return tr('Failed')
    case 'downloading': return tr('Downloading')
    case 'preparing': return tr('Preparing audio')
    case 'transcribing': return tr('Transcribing')
    case 'generating': return tr('Generating')
    default: return value
    }
}
function speechTime(ms) {
    const total=Math.floor(ms/1000)
    return [Math.floor(total/3600),Math.floor(total/60)%60,total%60].map(n=>String(n).padStart(2,'0')).join(':')
}
const uncertain=word=>word.confidence!=null && word.confidence<0.65
function comparableSpeech(job,other){
    return other.id!==job.id && other.has_speech && other.status==='completed' &&
        job.upload_id && other.upload_id===job.upload_id && job.track===other.track &&
        job.version===other.version &&
        Math.max(job.start_ms??0,other.start_ms??0)<Math.min(job.end_ms??Infinity,other.end_ms??Infinity)
}
function checkJob(job,detail){
    if(detail.id!==job.id || detail.track!==job.track ||
       detail.upload_id!==job.upload_id || detail.version!==job.version)
        throw Error(tr('Job changed. Reload the session.'))
    return detail
}
async function loadSpeech(path,job){
    return checkJob(job,await request(path+'/jobs/'+job.id))
}
function fullResult(card,path,job){
    const text=el('details')
    const body=el('p')
    text.append(el('summary',tr('Full text')),body)
    card.append(text)
    let pending
    text.ontoggle=async()=>{
        pending?.abort()
        body.textContent=''
        if(!text.open)return
        // A server from before summary support already sent the full result.
        if(typeof job.result==='string'){
            body.textContent=job.result
            return
        }
        const controller=pending=new AbortController()
        body.textContent=tr('Loading…')
        try{
            const response=await request(path+'/jobs/'+job.id+'?result=true','GET',undefined,{signal:controller.signal})
            if(!text.isConnected||!text.open||pending!==controller)return
            const result=checkJob(job,response).result
            if(typeof result!=='string')throw Error()
            body.textContent=result
        }catch{
            if(text.isConnected&&text.open&&pending===controller)
                body.textContent=tr('Result unavailable. Close and reopen to retry.')
        }
    }
}
// Compare decoder output only. Require a majority of both durations and
// skip ambiguous overlaps, including when a run split one word in two.
function speechDifferences(primary,other){
    function spans(segments){
        const items=[]
        for(const segment of segments){
            const units=segment.words.length?segment.words:[segment]
            for(const unit of units){
                if(unit.end_ms>unit.start_ms)items.push({segment,unit})
            }
        }
        // Different segments can overlap, even with sorted segment starts.
        items.sort((a,b)=>a.unit.start_ms-b.unit.start_ms)
        let end=0
        return items.filter(({unit},i)=>{
            const unique=unit.start_ms>=end && unit.end_ms<=(items[i+1]?.unit.start_ms??Infinity)
            end=Math.max(end,unit.end_ms)
            return unique
        })
    }
    const alternatives=spans(other)
    const differences=new Map()
    let cursor=0,compared=0
    for(const {segment,unit} of spans(primary)){
        while(cursor<alternatives.length && alternatives[cursor].unit.end_ms<=unit.start_ms)cursor++
        for(let index=cursor;index<alternatives.length;index++){
            const candidate=alternatives[index].unit
            if(candidate.start_ms>=unit.end_ms)break
            if(!!candidate.words!==!!unit.words)continue
            const overlap=Math.min(unit.end_ms,candidate.end_ms)-Math.max(unit.start_ms,candidate.start_ms)
            if(2*overlap<=Math.max(unit.end_ms-unit.start_ms,candidate.end_ms-candidate.start_ms))continue
            compared++
            if(unit.text.trim()!==candidate.text.trim()){
                if(!differences.has(segment))differences.set(segment,[])
                differences.get(segment).push([unit,candidate])
            }
            break
        }
    }
    return {differences,compared}
}
function speechScore(word){
    return word.confidence==null?tr('No confidence estimate'):tr('{score}% confidence').replace('{score}',Math.round(word.confidence*100))
}
function reviewSpeech(panel,path,detail,alternatives=[]){
    const {segments,upload_id,current_audio}=detail
    const source=path+'/audio/'+encodeURIComponent(detail.track)
    const audio=el('audio')
    audio.setAttribute('aria-label',tr('Recording'))
    const status=el('p',null,'muted')
    status.setAttribute('role','status')
    if(current_audio){
        panel.append(playbackBar(audio,tr))
        audio.onerror=()=>status.textContent=tr('Could not play the original recording. Check access and refresh this session.')
    }else panel.append(el('p',tr('This track was replaced. The timings below refer to the previous recording.')))
    let seekNumber=0
    const play=async(start,description)=>{
        const seek=++seekNumber
        status.textContent=description
        if(!current_audio || !panel.isConnected)return
        if(playing!==audio || audio.error){
            await request(source+'/listen','POST')
            if(!panel.isConnected || seek!==seekNumber)return
            stopAudio()
            playing=audio
            audio.src=serverBase()+'/api/v1'+source+'?upload_id='+encodeURIComponent(upload_id)
        }
        audio.currentTime=start/1000
        await audio.play()
    }
    if(detail.diarise)panel.append(el('small',segments.some(s=>s.speaker_number)?
        tr('Speaker numbers are suggestions for this job only. Existing labels are unchanged.'):
        tr('No clear speaker groups'),'muted'))
    const low=segments.filter(s=>s.words.some(uncertain))
    const controls=block(panel,'row')
    const count=el('small')
    count.setAttribute('role','status')
    const rows=el('div')
    let shown=segments, offset=0
    const size=15
    const previous=actionIcon('previous',tr('Previous'),()=>{offset-=size; render()})
    const next=actionIcon('next',tr('Next'),()=>{offset+=size; render()})
    controls.append(previous,count,next)
    const toggle=button(tr('Uncertain passages')+' ('+low.length+')',()=>{
        shown=shown===low?segments:low
        offset=0
        render()
    })
    if(low.length){
        controls.append(toggle)
        panel.append(el('small',tr('Underlined words have a token confidence below 65%. Select a word to inspect its estimate.')))
    }
    let comparison=0,differences=new Map(),different=[]
    const changed=button('',()=>{
        shown=shown===different?segments:different
        offset=0
        render()
    })
    if(alternatives.length){
        const selector=el('select')
        selector.setAttribute('aria-label',tr('Compare another speech result'))
        selector.append(el('option',tr('Compare another result…')))
        for(const job of alternatives){
            const range=job.start_ms==null?tr('Whole track'):job.start_ms/1000+'–'+job.end_ms/1000+' s'
            const date=job.started_ms?new Date(job.started_ms).toLocaleString(language):job.id.slice(0,8)
            selector.append(el('option',[taskLabel(job.kind),job.model||tr('Worker default'),range,date].join(' · ')))
        }
        changed.hidden=true
        controls.append(selector,changed)
        selector.onchange=async()=>{
            const ticket=++comparison
            const job=alternatives[selector.selectedIndex-1]
            differences=new Map()
            changed.hidden=true
            shown=segments
            offset=0
            status.textContent=job?tr('Comparing timed results…'):''
            render()
            if(!job)return
            try{
                const other=await loadSpeech(path,job)
                if(ticket!==comparison || !panel.isConnected)return
                const match=speechDifferences(segments,other.segments)
                differences=match.differences
                different=[...differences.keys()]
                changed.textContent=tr('Differences')+' ('+different.length+')'
                changed.hidden=!different.length
                status.textContent=match.compared?
                    tr('Compared {count} matching time spans. Ambiguous timings are skipped.').replace('{count}',match.compared):
                    tr('No matching time spans. Try another result.')
                render()
            }catch(error){
                if(ticket!==comparison || !panel.isConnected)return
                selector.selectedIndex=0
                status.textContent=tr('Comparison unavailable. Refresh the session to check access.')
            }
        }
    }
    panel.append(status,rows)
    function render(){
        for(const [button,list] of [[toggle,low],[changed,different]]){
            button.setAttribute('aria-pressed',String(shown===list))
            button.classList.toggle('active',shown===list)
        }
        previous.disabled=offset===0
        next.disabled=offset+size>=shown.length
        count.textContent=tr('{range} of {total}').replace('{range}',(offset+1)+'–'+Math.min(offset+size,shown.length))
            .replace('{total}',shown.length)
        rows.replaceChildren()
        for(const segment of shown.slice(offset,offset+size)){
            const row=block(rows,'speech-segment')
            const stamp=speechTime(segment.start_ms)
            const seek=button(stamp,()=>play(segment.start_ms,stamp+' · '+segment.text),'speech-time')
            seek.disabled=!current_audio
            seek.title=tr('Play from {time}').replace('{time}',stamp)
            seek.setAttribute('aria-label',seek.title)
            const phrase=el('p')
            row.append(seek,phrase)
            if(!segment.words.length)phrase.textContent=segment.text
            for(const word of segment.words){
                const score=speechScore(word)
                const hint=word.text+' · '+score+' · '+speechTime(word.start_ms)
                const target=button(word.text,()=>play(word.start_ms,hint),uncertain(word)?'speech-word uncertain':'speech-word')
                target.title=hint
                target.setAttribute('aria-label',hint)
                phrase.append(target,' ')
            }
            if(detail.diarise&&Number.isInteger(segment.speaker_number)){
                phrase.prepend(el('strong',tr('Speaker {number}').replace('{number}',segment.speaker_number)),' · ')
            }
            for(const [left,right] of differences.get(segment)??[]){
                const pair=el('span',null,'speech-difference')
                const describe=word=>word.text+(word.words?'':' · '+speechScore(word))
                const original=button(describe(left),()=>play(left.start_ms,describe(left)))
                const alternate=button(describe(right),()=>play(right.start_ms,describe(right)))
                original.disabled=alternate.disabled=!current_audio
                pair.append(original,el('small',tr('Other run')),alternate)
                phrase.append(pair)
            }
        }
    }
    render()
    return ()=>{comparison++; seekNumber++; if(playing===audio)stopAudio()}
}
function timedReview(card,path,job,history){
    const panel=el('section',null,'speech-review')
    panel.id='speech-'+job.id
    panel.setAttribute('aria-labelledby',card.id+'-heading')
    panel.hidden=true
    let close
    const open=button(tr('Review segments'),async()=>{
        if(!panel.hidden){
            close()
            panel.replaceChildren()
            panel.hidden=true
        }else{
            open.disabled=true
            try{
                const data=await loadSpeech(path,job)
                if(!card.isConnected)return
                close=reviewSpeech(panel,path,data,history.filter(other=>comparableSpeech(job,other)))
                panel.hidden=false
            }finally{open.disabled=false}
        }
        open.textContent=panel.hidden?tr('Review segments'):tr('Close review')
        open.setAttribute('aria-expanded',String(!panel.hidden))
    },'primary')
    open.setAttribute('aria-expanded','false')
    open.setAttribute('aria-controls',panel.id)
    card.append(open,panel)
}
function jobSpec(kind,version,recording,prompt,model,compute,start,end,scheduled) {
    const job={kind,version}
    if (scheduled) {
        const time=new Date(scheduled).getTime()
        if(!Number.isSafeInteger(time))throw Error(tr('Choose a valid local date and time.'))
        job.not_before_ms=time
    }
    if (kind==='llm')return {...job,prompt}
    Object.assign(job,{track:recording.track,upload_id:recording.upload_id})
    if(model)job.model=model
    if(compute)job.compute=compute
    if(start || end){
        const from=Math.round(Number(start)*1000),to=Math.round(Number(end)*1000)
        if(!end || !Number.isSafeInteger(from) || !Number.isSafeInteger(to) || from<0 || from>=to || to>4294967295)
            throw Error(tr('Set an end time after the start, in seconds.'))
        Object.assign(job,{start_ms:from,end_ms:to})
    }
    return job
}
function stopJobCheck(){
    if(jobsCheck!=null)clearTimeout(jobsCheck)
    jobsCheck=undefined
}
function scheduleJobCheck(history,active,update,retry){
    stopJobCheck()
    if(document.hidden||!navigator.onLine)return
    // The socket normally wins. Recover dropped notifications, check active
    // jobs more often, and honour earlier scheduled starts and lease expiry.
    const busy=history.some(j=>['queued','running'].includes(j.status)&&!['expired','scheduled'].includes(j.queue_state))
    const fallback=retry||(busy?5000:60000)
    const delay=history.reduce((ms,j)=>Number.isFinite(j.check_after_ms)&&j.check_after_ms>=0?
        Math.min(ms,Math.max(1000,j.check_after_ms+250)):ms,fallback)
    jobsCheck=setTimeout(()=>{
        jobsCheck=undefined
        if(active()&&!document.hidden&&navigator.onLine)update().catch(report)
    },delay)
}
function resumeJobCheck(){
    if(document.hidden||!navigator.onLine)stopJobCheck()
    else if(tab==='Jobs')$('view').firstElementChild?.refreshJobs?.().catch(report)
}
globalThis.addEventListener?.('online',resumeJobCheck)
document.addEventListener?.('visibilitychange',resumeJobCheck)
function jobHint(job){
    if(job.queue_state==='waiting')return tr('Waiting for a compatible worker. Check its connection and settings.')
    if(job.queue_state!=='expired')return ''
    if(job.kind==='llm')return tr('The lease expired. Submit a new prompt.')
    if(job.attempts>=3)return tr('The lease expired. Automatic retries are exhausted.')
    return tr('The lease expired. A compatible worker can retry this recording.')
}
async function jobs(page,path,version,access,reader){
    if(!Number.isSafeInteger(version)||version<1)throw Error(tr('Job changed. Reload the session.'))
    // Preserve the selected page, comparison and playback when other
    // changes arrive. Never reuse a card with stale recording permissions.
    const epoch=generation
    const records=new Map()
    const list=el('div')
    const active=()=>epoch===generation && page.isConnected && tab==='Jobs'
    let round=0, available=[], retry=0
    function remove({card}){
        if(playing && card.contains(playing))stopAudio()
        card.remove()
    }
    const update=async(initial=false)=>{
        if(!initial&&!active())return
        stopJobCheck()
        const ticket=++round
        const current=()=>ticket===round && epoch===generation && (initial||active())
        let tracks,history
        try{
            [tracks,history]=await Promise.all([
                access?.audio===false ? [] : request(path+'/audio'),
                request(path+'/jobs?summary=true')
            ])
        }catch(error){
            if(!current())return
            if([401,403,404].includes(error.status)){
                available=[]
                records.forEach(remove)
                records.clear()
            }else if(!initial){
                retry=Math.min(60000,retry*2||5000)
                scheduleJobCheck([],active,update,retry)
            }
            throw error
        }
        if(!current())return
        retry=0
        scheduleJobCheck(history,active,update)
        available=tracks
        const entries=history.map(({check_after_ms,...job})=>{
            const matches=job.has_speech ? history.filter(other=>comparableSpeech(job,other)).map(j=>j.id) : []
            const upload=tracks.find(t=>t.track===job.track)?.upload_id
            const review=reader && job.has_speech && job.version===version && job.status==='completed' &&
                ['microphone','speaker'].includes(job.track) && upload && upload===job.upload_id
                ? reader+'#review='+encodeURIComponent(job.id) : null
            return {job,key:JSON.stringify([job,matches,upload]),review}
        })
        const keys=new Map(entries.map(({job,key})=>[job.id,key]))
        for(const [id,record] of records){
            if(record.key!==keys.get(id)){
                remove(record)
                records.delete(id)
            }
        }
        // New and retried jobs move to the front. Insert only the changed
        // nodes so the browser never detaches a retained audio element.
        for(const [index,{job,key,review}] of entries.entries()){
            let record=records.get(job.id)
            if(!record){
                const card=jobCard(path,version,job,history,update,review)
                record={key,card}
                records.set(job.id,record)
            }
            const before=list.children[index]
            if(record.card!==before)list.insertBefore(record.card,before??null)
        }
        return true
    }
    page.refreshJobs=()=>update()
    if(editor()){
        page.append(button(tr('Submit a job'),()=>{
            const tracks=available
            let uncertain=false, operation
            const currentForm=()=>active() && $('popup').open && $('draft').contains(kind)
            const add=modal(tr('Send to a registered worker'),tr('Submit'),async()=>{
                if(!currentForm())throw Error(tr('Job changed. Reload the session.'))
                // A lost reply can mean the transaction committed. Never let
                // another click or Enter submit the same job from this form.
                if(uncertain){
                    try{
                        const receipt=await request(path+'/job-receipts/'+operation,'GET',null,
                            {signal:AbortSignal.timeout(15000)})
                        if(!currentForm())return false
                        if(!receipt?.id || receipt.version!==version ||
                            !['queued','running','completed','failed','cancelled'].includes(receipt.status))
                            throw Error()
                        notice(tr('Job received')+' · '+jobLabel(receipt.status))
                        update().catch(error=>{if(active())notice(error.message)})
                        return
                    }catch(error){
                        if(currentForm())report(Error(error.status===404?
                            tr('No receipt available yet. Check again before creating another job.'):
                            tr('Unable to check jobs. Copy your prompt before closing.')))
                    }
                    return false
                }
                const body=jobSpec(kind.value,version,tracks[track.selectedIndex],prompt.value,
                    model.value,compute.value,start.value,end.value,scheduled.value)
                if(body.kind!=='llm'&&diarise.checked)body.diarise=true
                operation=uid()
                body.operation_id=operation
                const fields=[kind,track,model,compute,start,end,scheduled,diarise]
                for(const field of fields)field.disabled=true
                prompt.readOnly=true
                const controller=new AbortController()
                const timeout=setTimeout(()=>controller.abort(),30000)
                try{
                    const receipt=await request(path+'/jobs','POST',body,{signal:controller.signal})
                    if(!receipt?.id || receipt.version!==version)throw Error()
                }catch(error){
                    if(!currentForm())return false
                    if([400,401,403,404,409,413,422,429].includes(error.status)){
                        for(const field of fields)field.disabled=false
                        prompt.readOnly=false
                        kind.onchange()
                        throw error
                    }
                    uncertain=true
                    submit.textContent=tr('Check jobs')
                    report(Error(tr('Submission unconfirmed. Check Jobs before submitting again. Copy any prompt you want to keep.')))
                    return false
                }finally{
                    clearTimeout(timeout)
                }
                update().catch(error=>{if(active())notice(error.message)})
            })
            const submit=$('draft').lastElementChild
            const kind=add(tr('Task'),tracks.length?'whisper':'llm','select',(tracks.length?['whisper','rewhisper','llm']:['llm']).map(t=>[taskLabel(t),t]))
            const track=add(tr('Recording'),tracks[0]?.track,'select',tracks.map(t=>[trackLabel(t.track),t.track]))
            const model=add(tr('Speech model'),'','select',[[tr('Worker default'),''],'small','medium','turbo','large'])
            const compute=add(tr('Worker'),'','select',[[tr('Any compatible worker'),''],['CPU','cpu'],[tr('GPU enabled'),'gpu']])
            const diarise=add(tr('Group voices for this job (diarisation)'))
            diarise.type='checkbox'
            diarise.parentElement.className='voice-groups'
            diarise.parentElement.prepend(diarise)
            const groups=el('small',tr('Anonymous suggestions only. Leave off for separate tracks or existing speaker labels.'),'muted')
            diarise.parentElement.after(groups)
            track.onchange=()=>{diarise.checked=false}
            const start=add(tr('Start in seconds (optional)'))
            const end=add(tr('End in seconds (optional)'))
            for(const input of [start,end]) Object.assign(input,{type:'number',min:0,step:0.001})
            const info=el('p',tr('Only standard mono 16 kHz, 16-bit PCM WAV clips limit worker access. Other formats or older servers may share the complete recording. A request waits for a worker configured with your chosen model and hardware.'),'muted')
            end.parentElement.after(info)
            const prompt=add(tr('Prompt sent to the worker'),'','textarea')
            const scheduled=add(tr('Start no earlier than (local time, optional)'))
            scheduled.type='datetime-local'
            kind.onchange=()=>{
                const llm=kind.value==='llm'
                groups.hidden=llm
                if(llm)diarise.checked=false
                for(const field of [track,model,compute,start,end,diarise]){
                    field.parentElement.hidden=llm
                    field.disabled=llm
                }
                info.hidden=llm
                prompt.parentElement.hidden=!llm
            }
            kind.onchange()
        },'primary'))
    }
    page.append(actionIcon('refresh',tr('Refresh'),page.refreshJobs))
    page.append(el('p',tr('Only you can see your results. Review them before editing the transcript.'),'muted'))
    page.append(list)
    await update(true)
}
function jobCard(path,version,job,history,update,review){
    const card=el('article',null,'job')
    card.id='job-'+job.id
    const state=job.queue_state==='expired'?tr('Interrupted'):
        job.queue_state==='scheduled'?tr('Scheduled'):jobLabel(job.status)
    const heading=el('h2',[taskLabel(job.kind),trackLabel(job.track),state,
        tr('Revision {version}').replace('{version}',job.version)].filter(Boolean).join(' · '))
    heading.id=card.id+'-heading'
    card.setAttribute('aria-labelledby',heading.id)
    card.append(heading)
    const plan=[job.model,job.compute?.toUpperCase()]
    if(job.diarise)plan.push(tr('Diarisation'))
    if(job.diarise&&job.status==='completed'&&!job.has_speech)plan.push(tr('No clear speaker groups'))
    if(job.started_ms && job.status==='completed')plan.push(new Date(job.started_ms).toLocaleString(language))
    if(job.start_ms!=null)plan.push(job.start_ms/1000+'–'+job.end_ms/1000+' s')
    if(job.not_before_ms)plan.push(tr('Scheduled for {time}').replace('{time}',new Date(job.not_before_ms).toLocaleString(language)))
    if(job.status==='queued' && job.earlier>0)plan.push(tr('Earlier jobs in this session')+' · '+job.earlier)
    if(job.phase && job.queue_state!=='expired')plan.push(jobLabel(job.phase)+' · '+tr('Attempt {count}').replace('{count}',job.attempts))
    if(job.started_ms && job.status==='running')plan.push(tr('Started {time}').replace('{time}',new Date(job.started_ms).toLocaleTimeString(language)))
    if(job.estimate_seconds)plan.push(tr('Estimated processing time')+' · '+speechTime(job.estimate_seconds*1000))
    if(plan.some(Boolean))card.append(el('p',plan.filter(Boolean).join(' · '),'muted'))
    const hint=jobHint(job)
    if(hint){
        const notice=el('p',hint,'job-warning')
        notice.setAttribute('role','status')
        card.append(notice)
    }
    if(job.version!==version)card.append(el('p',tr('This result belongs to an earlier transcript revision.'),'muted'))
    if(job.status==='completed')fullResult(card,path,job)
    if(job.has_speech)timedReview(card,path,job,history)
    if(review)card.append(link(tr('Review in editor'),review))
    const running=['queued','running'].includes(job.status)
    const control=action=>async()=>{
        const messages={cancel:tr('Cancel this job? The worker may have received its input already.'),
            retry:tr('Queue this job now with its original recording and settings?'),
            remove:tr('Remove this job and its result?')}
        if(!await ask(messages[action]))return
        const url=path+'/jobs/'+job.id
        if(action==='remove')await request(url,'DELETE')
        else await request(url+'/'+action,'POST')
        await update()
    }
    if(editor() && job.version===version && job.upload_id && ['cancelled','failed'].includes(job.status))
        card.append(button(tr('Retry now'),control('retry')))
    card.append(running?button(tr('Cancel'),control('cancel')):button(tr('Remove'),control('remove')))
    for(const action of card.children){
        if(action.tagName==='BUTTON'||action.tagName==='A')action.setAttribute('aria-describedby',heading.id)
    }
    return card
}
async function leaveCampaign(cid,name){
    const space=workspace, path=root(), epoch=accountNumber
    const members=await request(path+'/members?campaign_id='+cid)
    if(epoch!==accountNumber || space!==workspace)return
    const me=members.find(m=>m.user_id===space.user_id)
    if(!me)throw Error('Campaign membership changed. Refresh and try again.')
    const others=members.filter(m=>m.user_id!==me.user_id && !m.guest_until)
    const add=modal('Leave '+name+'?', 'Leave campaign', async()=>{
        if(epoch!==accountNumber || space!==workspace)throw Error('Your workspace changed.')
        const body={action:'leave'}
        if(me.campaign_owner){
            if(choice.value==='delete'){
                if(confirmation.value!=='DELETE')throw Error('Type DELETE to confirm permanent deletion.')
                Object.assign(body,{action:'delete',confirmation:confirmation.value})
            }else if(others.some(m=>m.user_id===choice.value)){
                Object.assign(body,{action:'transfer',successor:choice.value})
            }else throw Error('Choose a successor or delete the campaign.')
        }
        await request(path+'/campaigns/'+cid+'/leave','POST',body)
        if(epoch===accountNumber){
            $('popup').close()
            await start(space.id)
            notice(body.action==='transfer'?tr('Transfer sent. Check Campaign transfers in your account menu.'):
                body.action==='delete'?'Campaign deleted from this server.':'You left '+name+'.')
        }
    })
    const submit=$('draft').querySelector('button.primary')
    const message=el('p','You will lose access on all your devices. Shared work stays with the campaign. Local copies are unchanged.')
    submit.before(message)
    if(!me.campaign_owner)return
    message.textContent=tr('Sending a transfer pauses access for everyone. Acceptance disables public links and integrations and removes access grants and invitations. You can cancel a pending transfer from your account menu.')
    if(!others.length)message.append(' To transfer ownership, invite someone first and wait for them to join.')
    const choice=add('Campaign ownership','','select',[
        ['Choose an action',''],...others.map(m=>['Transfer to '+m.name,m.user_id]),['Delete all campaign data','delete']
    ])
    const warning=el('p','Deletion removes all server sessions, recordings, notes, discussions and jobs for everyone. It cannot be undone. Local copies and backups are unchanged.','danger')
    submit.before(warning)
    const confirmation=add('Type DELETE to confirm')
    confirmation.autocomplete='off'
    choice.onchange=confirmation.oninput=()=>{
        const remove=choice.value==='delete'
        if(!remove)confirmation.value=''
        warning.hidden=confirmation.parentElement.hidden=!remove
        submit.textContent=remove?'Delete campaign':'Send transfer'
        submit.classList.toggle('destructive',remove)
        submit.disabled=!choice.value || (remove&&confirmation.value!=='DELETE')
    }
    choice.onchange()
    choice.focus()
}
async function campaignAccess(id,name){
    const space=workspace, epoch=generation
    const path=root()+'/campaigns/'+id+'/access'
    const {members,sessions}=await request(path)
    if(space!==workspace || epoch!==generation || tab!=='Settings')return
    if(!members.length)return notice('Invite a member before configuring their session access.')
    let member, fields
    const add=modal('Session access · '+name,'Save access',async()=>{
        if(space!==workspace || !ownsCampaign(id) || member.user_id!==user.value)throw Error('Reopen campaign access.')
        const access=fields()
        if(access.publish && !member.policy?.publish &&
            !await ask('Allow '+member.name+' to replace complete transcripts for the selected sessions?'))return false
        await request(path+'/'+member.user_id,'PUT',access)
        if(space===workspace)notice('Saved session access for '+member.name+'.')
    })
    const user=add('Member',members[0].user_id,'select',members.map(m=>[m.name+' · '+m.role,m.user_id]))
    const controls=el('section',null,'access-rules')
    user.parentElement.after(controls)
    user.onchange=()=>{
        member=members.find(m=>m.user_id===user.value)
        controls.replaceChildren()
        fields=accessFields(controls,member,sessions)
    }
    user.onchange()
}
function accessFields(panel,member,sessions){
    const previous=member.policy, canEdit=['editor','gm'].includes(member.role)
    function check(parent,title,checked){
        const field=el('input'), label=el('label')
        field.type='checkbox'
        field.checked=checked
        label.append(field,el('span',title))
        parent.append(label)
        return field
    }
    function selection(title,options,allowed){
        const group=el('fieldset')
        group.append(el('legend',title))
        panel.append(group)
        const all=check(group,'All current and future '+title.toLowerCase(),allowed==null)
        const list=block(group,'access-list')
        const choices=options.map(([label,key])=>[key,check(list,label,allowed?.includes(key)??false)])
        if(!choices.length)list.append(el('small','None available'))
        all.onchange=()=>list.hidden=all.checked
        all.onchange()
        return ()=>all.checked?null:choices.filter(([,box])=>box.checked).map(([key])=>key)
    }
    const selectedIds=selection('Sessions',sessions.map(s=>[s.name+' · '+s.id.slice(0,8),s.id]),previous?.sessions)
    const transcript=check(panel,'Read transcripts, highlights and references',previous?.transcript??true)
    const audio=check(panel,'Play recordings',previous?.audio??true)
    const names=new Set([...sessions.flatMap(s=>s.tracks),...(previous?.tracks||[])])
    const tracks=selection('Track names',[...names].sort().map(n=>[n,n]),previous?.tracks)
    const copy=check(panel,'Allow device copies and exports',previous?.copy??true)
    panel.append(el('p','Turning this off keeps sessions in the browser. Readers can still retain text or audio they receive.','muted'))
    const edit=check(panel,'Edit transcripts and upload recordings',canEdit && (previous?.edit??true))
    edit.disabled=!canEdit
    const publish=check(panel,'Publish and replace sessions',previous?.publish??false)
    const update=()=>{
        publish.disabled=!(canEdit && transcript.checked && copy.checked && edit.checked)
        if(publish.disabled)publish.checked=false
    }
    transcript.onchange=copy.onchange=edit.onchange=update
    update()
    panel.append(el('p','Only GMs and editors can edit or publish. Worker jobs require transcript, edit and copy access. Notebook audiences remain separate.','muted'))
    return ()=>({role:member.role,revision:previous?.revision??null,
        sessions:selectedIds(),tracks:tracks(),transcript:transcript.checked,audio:audio.checked,
        copy:copy.checked,edit:edit.checked,publish:publish.checked})
}
// A reserved scope keeps the legacy null (all campaigns) invitation unambiguous.
const workspaceOnly='00000000-0000-0000-0000-000000000000'
function inviteCampaign(path,campaigns){
    let email,send
    const add=modal('New invitation','Create invitation',async submitter=>{
        const body={role:role.value,campaign_id:campaign.value||null,
            hold_sessions:!!campaign.value && campaign.value!==workspaceOnly && start.value==='hold'}
        if(send && email && send===submitter){
            if(!email.value.trim()){email.focus();return false}
            body.email=email.value.trim()
        }
        const result=await request(path+'/invitations','POST',body)
        if(campaign.isConnected && $('popup').open)shareInvitation(result)
        return false
    })
    const role=add('Role','viewer','select',['viewer','player','editor','gm'])
    const campaign=add('Scope',campaigns[0][1],'select',campaigns)
    const start=add('Initial session access','hold','select',[
        ['Notebook only until configured','hold'],['All current and future sessions','all']])
    if(workspace?.smtp_enabled){
        email=add(tr('Recipient email'))
        email.type='email'
        send=el('button',tr('Send invitation'))
        send.type='submit'
        $('draft').append(send)
    }
    const warning=el('p','','muted')
    start.parentElement.after(warning)
    start.onchange=campaign.onchange=()=>{
        start.parentElement.hidden=!campaign.value || campaign.value===workspaceOnly
        warning.textContent=campaign.value===workspaceOnly?tr('No campaigns are shared until separately invited.'):
            !campaign.value?'This role applies to all current and future campaigns.':
            start.value==='hold'?'Visible Notebook entries are available when they join. Use Session access to share transcripts and audio later.':
            'Members can read and copy transcripts and recordings as soon as they join.'
    }
    campaign.onchange()
}
async function pendingInvitations(space,campaign=null){
    const title=campaign?.name||'All current and future campaigns'
    const base='/workspaces/'+space.id+'/invitations'
    const scope=campaign?'?campaign_id='+encodeURIComponent(campaign.id):''
    modal('Pending invitations · '+title,'Done',()=>{})
    const list=el('div')
    const more=button('Load more invitations',load)
    $('draft').lastElementChild.before(el('p','Match the reference shown when the code was created. Private codes cannot be displayed again.','muted'),list,more)
    const current=()=>workspace===space&&list.isConnected&&$('popup').open
    let after=''
    async function load(){
        if(!current())return
        more.disabled=true
        try{
            const rows=await request(base+scope+(after?(scope?'&':'?')+'after='+after:''))
            if(!current())return
            if(!after&&!rows.length)list.append(el('p','No pending invitations.'))
            for(const item of rows){
                const card=block(list,'card')
                const label='#'+item.id.slice(0,8)+' · '+item.role
                const scopeText=item.hold_sessions?'Notebook only until configured':'Role defaults'
                const revoke=button(tr('Revoke'),async()=>{
                    if(!current()||!await ask('Revoke invitation '+label+' for '+title+'?'))return
                    revoke.disabled=true
                    try{
                        await request(base+'/'+item.id+scope,'DELETE')
                        if(current())card.replaceChildren(el('p',label+' · Revoked'))
                    } catch(error){
                        if(current()&&error.status===404)card.replaceChildren(el('p',label+' · No longer pending. Check membership before sending another code.'))
                        else if(current()){revoke.disabled=false;throw error}
                    }
                })
                card.append(el('strong',label),el('p',scopeText+' · Expires '+new Date(item.expires).toLocaleString()),revoke)
                after=item.id
            }
            more.hidden=rows.length<50
        } finally {more.disabled=false}
    }
    await load()
}
function changeMember(space,member,transfer,hint){
    const path='/workspaces/'+space.id+'/members/'+member.user_id
    const add=modal((transfer?'Transfer ownership to ':'Change role for ')+member.name,
        transfer?'Transfer workspace':'Save role',async()=>{
        if(workspace!==space)throw Error('Your workspace changed.')
        const role=transfer?'owner':field.value
        if(transfer && field.value!=='TRANSFER')throw Error('Type TRANSFER to confirm.')
        if(role===member.role)throw Error('Choose a different role.')
        await request(path,'PATCH',{role,expected_role:member.role,campaign_id:member.campaign_id,
            confirmation:transfer?field.value:undefined,suggestion:hint?.id})
        if(workspace===space)await settings()
    })
    const field=transfer?add('Type TRANSFER to confirm'):add('Role',hint?.role??member.role,'select',['viewer','player','editor','gm'])
    if(hint){
        field.disabled=true
        field.parentElement.before(el('p','Single sign-on suggests changing '+member.role+' to '+hint.role+'. The new role will remain until changed manually, even if the provider group changes.'))
    }
    field.parentElement.before(el('p',transfer?
        'You will become an editor. The new owner can administer the workspace and publish campaigns. Ownership does not grant GM access. Separate campaign grants remain in place. Unused invitations expire.':
        'The current scope and separate campaign grants stay in place. Switching to player or viewer cancels pending and active jobs for this member.'))
    field.required=true
}
async function accountActivity(){
    const epoch=accountNumber
    modal(tr('Account activity'),tr('Done'),()=>{})
    const list=el('div')
    $('draft').lastElementChild.before(el('p',tr('Your latest 50 successful sign-ins and security changes on this server, across all workspaces.'),'muted'),list)
    const events=await request('/account/activity')
    if(epoch!==accountNumber||!list.isConnected||!$('popup').open)return
    if(!events.length)list.append(el('p',tr('No account activity recorded yet.')))
    for(const event of events){
        const row=block(list,'row card')
        row.append(el('strong',event.action),el('small',new Date(event.at).toLocaleString()))
    }
}
async function workspaceActivity(space){
    modal('Workspace activity','Done',()=>{})
    const page=el('div')
    const form=$('draft')
    const more=button('Load earlier activity',load)
    form.lastElementChild.before(page,more)
    let cursor
    async function load(){
        if(workspace!==space || !page.isConnected)return
        more.disabled=true
        try {
            const events=await request('/workspaces/'+space.id+'/audit'+(cursor?'?before='+cursor:''))
            if(workspace!==space || !page.isConnected)return
            if(!cursor && !events.length)page.append(el('p','No administrative changes recorded yet.'))
            for(const event of events){
                const card=block(page,'card')
                card.append(el('small',new Date(event.at).toLocaleString()),el('p',
                    [event.actor,event.action,event.subject,[event.previous,event.next].filter(Boolean).join(' → ')].filter(Boolean).join(' · ')))
                cursor=event.id
            }
            more.hidden=events.length<50
        } finally {more.disabled=false}
    }
    await load()
}
function recordingUsage(view,space,data){
    const size=n=>n===null?'Unlimited':n<1048576?n.toLocaleString()+' bytes':(n/1048576).toLocaleString(undefined,{maximumFractionDigits:2})+' MiB'
    const limits=[data.owner_limit,data.operator_limit].filter(n=>n!==null)
    const ceiling=limits.length?Math.min(...limits):null
    view.append(el('h3','Workspace usage'))
    const card=block(view,'card')
    card.append(el('strong',data.members+' members · '+data.sessions+' sessions · '+data.tracks+' tracks'),
        el('p',size(data.received)+' stored · '+size(data.reserved)+' reserved including '+data.pending+' unfinished uploads'),
        el('p','Recording limit · '+size(ceiling)+(ceiling===null?'':' · '+size(Math.max(0,ceiling-data.reserved))+' available')),
        el('small','Workspace ID · '+space.id))
    if(data.pressure==='full')card.append(el('strong','Recording limit reached. New reservations are blocked. Existing uploads can finish.'))
    if(data.pressure==='high')card.append(el('strong','At least 80% of the recording limit is reserved.'))
    if(data.retired_bytes>0)card.append(el('p',size(data.retired_bytes)+' of stored audio belongs to retired uploads. Ask your operator about cleanup.'))
    if(ceiling>0){
        const used=el('progress')
        used.max=ceiling
        used.value=Math.min(data.reserved,ceiling)
        used.setAttribute('aria-label','Recording storage reserved')
        card.append(used)
    }
    const actions=block(card,'actions')
    actions.append(button('Recording limit…',()=>{
        const add=modal('Workspace recording limit','Save limit',async()=>{
            if(space!==workspace)throw Error('Your workspace changed.')
            const bytes=field.value===''?null:Math.round(Number(field.value)*1048576)
            if(bytes!==null && (!Number.isSafeInteger(bytes)||bytes<0))throw Error('Enter a valid size in MiB.')
            await request('/workspaces/'+space.id+'/usage','PUT',{expected:data.owner_limit,bytes})
            if(space===workspace)await settings()
        })
        const field=add('Limit in MiB',data.owner_limit===null?'':data.owner_limit/1048576)
        Object.assign(field,{type:'number',min:0,step:'any'})
        field.parentElement.after(el('p','Server limit · '+size(data.operator_limit)+'. The lower limit applies. Clear to remove the workspace limit or enter zero to stop new uploads. Existing recordings and reservations stay available.'))
    }),actionIcon('refresh',tr('Refresh usage'),settings))
}
// Match the eight-character reference shown by the desktop. It is a hint,
// never an identifier for revocation. Keep collisions visible for comparison.
function deviceList(view,devices,epoch){
    const account=accountNumber
    const current=()=>account===accountNumber && epoch===generation && tab==='Settings' && view.isConnected
    const names=new Map(devices.map(d=>[d.id,d.label]))
    const search=el('input')
    search.type='search'
    search.autocomplete='off'
    search.spellcheck=false
    search.placeholder=tr('Find a device by name or #reference')
    search.setAttribute('aria-label',search.placeholder)
    const status=el('small')
    status.setAttribute('role','status')
    view.append(search,status)
    const rows=devices.map(d=>{
        const row=block(view,'row card')
        const reference='#'+d.id.slice(0,8)
        const dates=[d.created && tr('Connected')+' '+new Date(d.created).toLocaleString(),
            tr('Expires')+' '+new Date(d.expires).toLocaleString()].filter(Boolean).join(' · ')
        const title=el('strong')
        title.append(el('bdi',d.label),' · ',el('code',reference))
        if(d.current)title.append(' · '+tr('Current'))
        const details=el('small')
        if(d.kind==='qr'){
            details.append(tr('QR login'))
            if(names.has(d.approved_by))details.append(' · '+tr('Approved by')+' ',el('bdi',names.get(d.approved_by)),' #'+d.approved_by.slice(0,8))
        }else details.append(d.kind==='browser'?tr('Browser'):tr('App or token'))
        details.append(' · '+dates)
        row.append(title,details)
        if(!d.current){
            const revoke=button(tr('Revoke'),()=>{
                if(!current()||row.hidden)return
                modal(tr('Revoke this login?'),tr('Revoke'),async()=>{
                    if(!current())throw Error(tr('Your session changed.'))
                    await request('/devices/'+d.id,'DELETE')
                    if(current())await settings()
                })
                const form=$('draft')
                const summary=el('div',null,'card')
                summary.append(title.cloneNode(true),el('br'),details.cloneNode(true))
                form.prepend(summary)
                if(d.kind==='device')form.lastElementChild.before(
                    el('p',tr('This also ends any QR logins approved by this device.')))
            })
            revoke.setAttribute('aria-label',tr('Revoke')+' '+reference+' · '+d.label)
            row.append(revoke)
        }
        return {row,reference,name:d.label.toLowerCase()}
    })
    search.oninput=()=>{
        const query=search.value.trim().toLowerCase()
        const byReference=query.startsWith('#')
        const prefix=byReference?query:'#'+query
        let count=0
        for(const {row,name,reference} of rows){
            row.hidden=!reference.startsWith(prefix) && (byReference||!name.includes(query))
            if(!row.hidden)count++
        }
        status.textContent=count?tr('Devices')+' · '+count+' / '+rows.length:tr('No matching devices.')
    }
    search.oninput()
}

async function settings(){
    stopJobCheck()
    tab='Settings'
    const epoch=++generation
    stopAudio()
    const view=el('div')
    const path=workspace&&root()
    view.append(el('p',workspace?.username || 'Account','kicker'),el('h1',tr('Settings')))
    if(!demo && sessionStorage.getItem('pwq.qr'+serverBase())){
        view.append(el('p',tr('Sign in with a password or linked provider to manage account security.')))
        $('view').replaceChildren(view)
        return
    }
    view.append(el('h3',tr('Security')),button(tr('Contact email'),changeEmail))
    if(typeof playerCharacters==='function')view.append(button(tr('My characters'),()=>playerCharacters()))
    view.append(el('h3',tr('Password')),button('Change password…',()=>{
        const add=modal('Sign out all devices','Change password and sign out',async()=>{
            if(next.value!==again.value)throw Error('New passwords must match.')
            await request('/account/password','POST',{current:current.value,replacement:next.value})
            reset()
            notice('Password changed. Sign in again on each device.')
        })
        const current=add(tr('Current password'))
        const next=add('New password (12 to 512 bytes)')
        const again=add('Repeat new password')
        for(const input of [current,next,again]){
            Object.assign(input,{type:'password',required:true,autocomplete:input===current?'current-password':'new-password'})
        }
        again.parentElement.after(el('p','All browser sessions and device tokens will be revoked. Linked sign-in providers stay connected.','muted'))
    }))
    const campaigns=[...new Map((catalog?.sessions||[]).map(s=>[s.campaign_id,s.campaign])).entries()].map(([id,name])=>[name,id])
    if(campaigns.length||workspace?.role==='owner')view.append(el('h3',tr('Campaigns')))
    if(workspace?.role==='owner')view.append(button(tr('New Campaign'),createCampaign))
    const campaignSearch=el('input')
    campaignSearch.type='search'
    campaignSearch.placeholder=tr('Search campaign')
    campaignSearch.setAttribute('aria-label',campaignSearch.placeholder)
    if(campaigns.length>1)view.append(campaignSearch)
    const cards=block(view,'campaign-list')
    campaignSearch.oninput=()=>{
        const query=campaignSearch.value.trim().toLowerCase()
        for(const row of cards.children)row.hidden=!row.firstElementChild.textContent.toLowerCase().includes(query)
    }
    for(const [name,id] of campaigns){
        const row=block(cards,'row card')
        const owned=ownsCampaign(id)
        row.append(el('strong',name),el('small',owned?'Campaign owner':'Member'))
        const actions=block(row,'row')
        if(owned)actions.append(button('Session access…',()=>campaignAccess(id,name)),
            button('Invite',()=>inviteCampaign(path,[[name,id]])),
            button('Pending invitations',()=>pendingInvitations(workspace,{name,id})))
        if(typeof playerCharacters==='function')actions.append(button(tr('Characters'),()=>playerCharacters(id,name)))
        actions.append(button('Leave campaign…',()=>leaveCampaign(id,name)))
    }

    view.append(el('h3',tr('Devices')))
    const devices=await request('/devices')
    if(epoch!==generation)return
    const manageDevices=block(view,'actions')
    manageDevices.append(button(tr('Account activity'),accountActivity),button(tr('New device token'),()=>{
        const add=modal(tr('Connect a device'),tr('Create token'),async()=>{
            const result=await request('/devices','POST',{label:label.value})
            showKey(tr('Device token'),result.token)
            await settings()
            return false
        })
        const label=add(tr('Device name'))
        label.required=true
    },'primary'))
    if(devices.some(d=>!d.current))manageDevices.append(button(tr('Sign out other devices…'),()=>{
        const add=modal(tr('Keep only this browser session'),tr('Sign out other devices'),async()=>{
            await request('/account/logout-others','POST',{current:password.value})
            password.value=''
            await settings()
            notice(tr('Other devices signed out.'))
        })
        const password=add(tr('Current password'))
        Object.assign(password,{type:'password',required:true,autocomplete:'current-password'})
        password.parentElement.after(el('p',tr('Other browsers, app tokens and QR sessions will be signed out. Your password and linked providers stay the same. Downloaded copies remain on those devices.'),'muted'))
    }))
    deviceList(view,devices,epoch)
    const {enabled,linked}=await request('/oauth/providers')
    const providers=[...new Set([...enabled,...linked])]
    if(providers.length){
        view.append(el('h3','Sign in to the app'),el('p','Link an identity you control. Unlinking stops new sign-ins. Revoke existing devices above.'))
        for(const key of providers){
            const name=({discord:'Discord',google:'Google',facebook:'Facebook',oidc:'Single sign-on'})[key]
            const active=linked.includes(key)
            block(view,'row card').append(el('strong',name),button(active?'Unlink':'Link',async()=>{
                if(!await ask((active?'Unlink ':'Link ')+name+' for this account?'))return
                const path='/oauth/link/'+key
                if(active){await request(path,'DELETE'); await settings()}
                else {const {url}=await request(path,'POST');location.assign(url)}
            }))
        }
    }
    view.append(el('h3','Workspaces'))
    const actions=block(view,'actions')
    for(const join of [false,true]){
        const title=join?'Join workspace':'Create workspace'
        actions.append(button(title,()=>{
            const add=modal(title,join?'Join':'Create',async()=>{
                if(join && input.value.trim().startsWith(invitationUrl(''))){
                    rememberInvitation(invitationCode(input.value))
                    $('popup').close()
                    await reviewInvitation()
                    return false
                }
                if(join){
                    await joinedWorkspace(await request('/join','POST',{invitation:input.value}))
                    return false
                }
                const result=await request('/workspaces','POST',{name:input.value})
                await start(result.id)
                if(Number.isSafeInteger(result.operator_limit)){
                    notice('Workspace created. Recording limit set by the operator · '+result.operator_limit.toLocaleString()+' bytes.')
                }
            })
            const input=add(join?'Invitation code':'Workspace name')
            input.required=true
        }))
    }
    if(workspace?.role==='owner'){
        const [members,hints]=await Promise.all([request(path+'/members'),request(path+'/role-hints')])
        if(epoch!==generation)return
        const proposals=new Map(hints.map(h=>[h.user_id,h]))
        view.append(el('h3',workspace.name+' · Members'))
        const users=block(view,'actions')
        const space=workspace
        users.append(button('Workspace activity',()=>workspaceActivity(space)),button('Invite member',()=>inviteCampaign(path,[[tr('Workspace only'),workspaceOnly],...campaigns.filter(([,id])=>ownsCampaign(id)),['All current and future campaigns','']])),
            button(tr('Pending workspace-only invitations'),()=>pendingInvitations(space,{id:workspaceOnly,name:tr('Workspace only')})),
            button('Pending workspace invitations',()=>pendingInvitations(space)),
            button('Expire all invitations',async()=>{
                if(workspace!==space||!await ask('Expire all unused invitations for '+space.name+', including campaign invitations?'))return
                await request(path+'/invitations','DELETE')
                if(workspace===space)notice('Unused invitations expired.')
            }))
        for(const m of members){
            const row=block(view,'row card')
            row.append(el('strong',m.name),el('span',m.role+' · '+(m.campaign_id===workspaceOnly?tr('Workspace only'):m.campaign_id?(catalog.sessions.find(s=>s.campaign_id===m.campaign_id)?.campaign||'One campaign'):'All campaigns')))
            if(m.role!=='owner'){
                const hint=proposals.get(m.user_id)
                if(hint)row.append(button('Review SSO · '+hint.role+'…',()=>changeMember(space,m,false,hint),'primary'))
                row.append(button('Change role…',()=>changeMember(space,m,false)))
                if(!m.campaign_id)row.append(button('Transfer ownership…',()=>changeMember(space,m,true)))
            }
            if(!m.protected)row.append(button(tr('Remove'),async()=>{if(await ask('Remove this member from the workspace?')){
                await request(path+'/members/'+m.user_id,'DELETE');await settings()
            }}))
        }
        recordingUsage(view,space,await request(path+'/usage'))
        view.append(el('h3','Workers'),button('Register worker',()=>{
            const add=modal('Register worker',tr('Create token'),async()=>{
                const result=await request(path+'/workers','POST',{name:name.value,capabilities:kind.value==='all'?['whisper','rewhisper','llm']:kind.value.split(',')})
                showKey('Worker token',result.token)
                await settings()
                return false
            })
            const name=add('Worker name')
            const kind=add('Tasks','whisper,rewhisper','select',[['Whisper and Rewhisper','whisper,rewhisper'],['Language model','llm'],['All','all']])
        }))
        for(const w of await request(path+'/workers')){
            const row=block(view,'row card')
            row.append(el('strong',w.name),el('small',w.capabilities.join(', ')),el('small',[w.compute?.toUpperCase(),w.models?.join(', ')].filter(Boolean).join(' · ')),button(tr('Revoke'),async()=>{
                await request(path+'/workers/'+w.id,'DELETE');await settings()
            }))
        }
    }
    if(epoch===generation)$('view').replaceChildren(view)
}
if(demo)demo.mount()
if(!demo && typeof mountCollections==='function')mountCollections()
if(typeof accountMenu==='function')accountMenu()
if(!demo && typeof mountInvitations==='function')mountInvitations()

// Build only trusted DOM nodes. User text is never parsed as HTML.
// Decode only bounded, static PNGs. Drop metadata before both display and
// upload, preserving transparency and the original compressed image data.
function cleanPng(bytes){
    const invalid=()=>{throw Error('Choose a valid static PNG up to 2048 × 2048 and 512 KiB.')}
    if(bytes.length<45 || bytes.length>524288 ||
        ![137,80,78,71,13,10,26,10].every((n,i)=>bytes[i]===n))invalid()
    const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.length)
    const clean=new Uint8Array(bytes.length)
    clean.set(bytes.subarray(0,8))
    let used=8,data=false
    for(let i=8;i+12<=bytes.length;){
        const size=view.getUint32(i), end=i+12+size
        const type=String.fromCharCode(...bytes.subarray(i+4,i+8))
        if(end>bytes.length || (i===8)!==(type==='IHDR'))invalid()
        if(type==='IHDR' && (size!==13 ||
            [view.getUint32(16),view.getUint32(20)].some(n=>n<1||n>2048)))invalid()
        if(type==='IDAT')data=true
        if(['IHDR','PLTE','tRNS','IDAT','IEND'].includes(type)){
            clean.set(bytes.subarray(i,end),used)
            used+=end-i
        } else if(['acTL','fcTL','fdAT'].includes(type)||!/^[a-z][a-zA-Z]{3}$/.test(type))invalid()
        if(type==='IEND'){
            if(!data || size || end!==bytes.length)invalid()
            return clean.subarray(0,used)
        }
        i=end
    }
    invalid()
}

async function notebookPng(value){
    let bytes
    if(typeof value==='string'){
        if(value.length>699052)throw Error('Image exceeds 512 KiB.')
        bytes=Uint8Array.from(atob(value),c=>c.charCodeAt(0))
    } else {
        if(!(value instanceof File)||!value.size||value.size>524288)throw Error('Choose a PNG up to 512 KiB.')
        bytes=new Uint8Array(await value.arrayBuffer())
    }
    bytes=cleanPng(bytes)
    let raw=''
    for(let i=0;i<bytes.length;i+=8192)raw+=String.fromCharCode(...bytes.subarray(i,i+8192))
    const png=btoa(raw), image=el('img')
    image.src='data:image/png;base64,'+png
    try{await image.decode()}catch{throw Error('This PNG could not be decoded.')}
    return {image,png}
}

function picture(path,item,illustration,valid,file){
    const alt=illustration?.alt || item?.title || 'Cover'
    const figure=el('figure',null,'cover')
    const load=async()=>{
        if(!valid())return
        figure.replaceChildren(el('small','Loading · '+alt))
        try {
            if(illustration && !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(illustration.id))throw Error('Invalid illustration ID.')
            const route=illustration?'images/'+encodeURIComponent(illustration.id):'image'
            const value=file||(item.local?(illustration?item.images.find(v=>v.id===illustration.id)?.png:item.png):await request(path+'/'+item.id+'/'+route+'?base='+item.version))
            if(!valid())return
            let image
            if(demo && (value==='chart'||value==='beacon')){
                image=el('img')
                image.src=serverBase()+'/'+value+'.png'
                await image.decode()
            }else image=(await notebookPng(value)).image
            if(!valid())return
            image.alt=alt
            if(!document.fullscreenEnabled){figure.replaceChildren(image);return}
            const zoom=button('',()=>document.fullscreenElement ? document.exitFullscreen() : figure.requestFullscreen())
            zoom.setAttribute('aria-label','Enlarge '+alt)
            zoom.append(image)
            figure.replaceChildren(zoom)
        }catch{
            if(valid())figure.replaceChildren(el('small','Image unavailable · '+alt),button('Retry image',load))
        }
    }
    load()
    return figure
}

const imageMarker=id=>'![[image:'+id+']]'
function illustrationLabel(value){
    if(!value.trim() || /[\x00-\x1f\x7f-\x9f]/.test(value) || new TextEncoder().encode(value).length>240)
        throw Error('Describe each illustration in 1–240 UTF-8 bytes without control characters.')
    return value.trim()
}

function illustrationEditor(panel,text,item,path,valid){
    const gallery=el('fieldset',null,'illustrations')
    panel.append(gallery)
    gallery.append(el('legend','Illustrations'),el('small',
        'Up to four static PNGs, each 2048 × 2048 and 512 KiB maximum. Every reader sees every image, even without a marker. Keep private images in a separate restricted note.'))
    const list=block(gallery,'image-list')
    const add=button('Add illustration',()=>append())
    gallery.append(add)
    const rows=[]
    function order(){
        add.disabled=rows.length>=4
        rows.forEach(({group,legend,up,down},index)=>{
            legend.textContent='Illustration '+(index+1)
            up.disabled=index===0
            down.disabled=index===rows.length-1
            list.append(group)
        })
    }
    function append(existing){
        if(rows.length>=4)return
        const id=existing?.id||uid(), group=el('fieldset')
        const legend=el('legend')
        const alt=el('input'), file=el('input')
        alt.required=true
        alt.value=existing?.alt||''
        file.type='file'
        file.accept='image/png'
        file.required=!existing
        const description=el('label','Alternative text')
        const upload=el('label',existing?'Replace PNG (optional)':'Choose PNG')
        description.append(alt)
        upload.append(file)
        const current=()=>valid() && rows.includes(row)
        const thumb=block(group,'image-thumb')
        const show=()=>{
            const chosen=file.files[0]
            thumb.replaceChildren()
            if(chosen || existing)thumb.append(picture(path,item,{id,alt:alt.value||'Illustration'},()=>current()&&file.files[0]===chosen,chosen))
        }
        file.onchange=show
        const marker=imageMarker(id)
        const place=button('Insert at cursor',()=>{
            const lines=text.value.split('\n')
            const existing=lines.findIndex(line=>line.trim()===marker)
            if(existing>=0){
                const start=lines.slice(0,existing).reduce((n,line)=>n+line.length+1,0)
                text.setSelectionRange(start,start+lines[existing].length)
            }else{
                const a=text.selectionStart
                text.setRangeText((a&&text.value[a-1]!=='\n'?'\n':'')+marker+'\n',a,a,'end')
                text.dispatchEvent(new Event('input',{bubbles:true}))
            }
            text.focus()
        })
        const move=offset=>{
            const index=rows.indexOf(row), target=index+offset
            if(index<0||target<0||target>=rows.length)return
            rows.splice(index,1)
            rows.splice(target,0,row)
            text.dispatchEvent(new Event('input',{bubbles:true}))
            order()
            alt.focus()
        }
        const up=button('Move up',()=>move(-1)),down=button('Move down',()=>move(1))
        const remove=button(tr('Remove'),()=>{
            if(!current())return
            rows.splice(rows.indexOf(row),1)
            group.remove()
            text.value=text.value.split('\n').filter(line=>line.trim()!==marker).join('\n')
            text.dispatchEvent(new Event('input',{bubbles:true}))
            order()
            add.focus()
        })
        const row={group,legend,alt,file,id,up,down}
        rows.push(row)
        group.prepend(legend)
        group.append(description,upload)
        block(group,'actions').append(place,up,down,remove)
        order()
        if(existing)show()
        else {
            text.dispatchEvent(new Event('input',{bubbles:true}))
            file.focus()
        }
    }
    for(const entry of item?.images||[])append(entry)
    return {
        snapshot:()=>rows.map(({id,alt,file})=>({id,alt:alt.value,file:file.files[0]}))
    }
}

function noteProse(value,illustrations=[],render){
    const remaining=new Map(illustrations.map(entry=>[imageMarker(entry.id),entry]))
    const prose=el('div',null,'note-prose')
    let list
    for(const line of value.split('\n')){
        const illustration=remaining.get(line.trim())
        if(illustration){
            list=null
            prose.append(render(illustration))
            remaining.delete(line.trim())
            continue
        }
        const [,prefix='',body]=line.match(/^(#{1,3} |> |- )?(.*)$/s)
        if(prefix!=='- ') list=null
        if(prefix==='- '&&!list){list=el('ul');prose.append(list)}
        const paragraph=el(prefix.startsWith('#')?(prefix==='### '?'h3':'h2'):prefix==='> '?'blockquote':list?'li':'p')
        for(const part of body.split(/(\*\*\*[^*]+\*\*\*|\*\*[^*]+\*\*|\*[^*]+\*)/g)){
            if(part.startsWith('***')&&part.endsWith('***')&&part.length>6){
                const bold=el('strong')
                bold.append(el('em',part.slice(3,-3)))
                paragraph.append(bold)
            }
            else if(part.startsWith('**')&&part.endsWith('**')&&part.length>4)paragraph.append(el('strong',part.slice(2,-2)))
            else if(part.startsWith('*')&&part.endsWith('*')&&part.length>2)paragraph.append(el('em',part.slice(1,-1)))
            else paragraph.append(part)
        }
        const container=list||prose
        container.append(paragraph)
    }
    for(const entry of remaining.values())prose.append(render(entry))
    return prose
}

// Textarea offsets are UTF-16, just like slice and setRangeText. Format whole
// paragraphs for block commands. Image placement markers always stand alone.
function formatRange(value,start,end,mark){
    const inline=mark==='*'||mark==='**'
    const from=start?value.lastIndexOf('\n',start-1)+1:0
    const next=value.indexOf('\n',end>start?end-1:end)
    const to=next<0?value.length:next
    const marker=/^\s*!\[\[image:[^\]]+\]\]\s*$/
    if(value.slice(from,to).split('\n').some(line=>marker.test(line)))return null
    if(!inline){
        const lines=value.slice(from,to).split('\n')
        const remove=lines.every(line=>!line || line.startsWith(mark)) && lines.some(Boolean)
        const result=lines.map(line=>{
            if(!line && lines.length>1)return ''
            if(remove)return line.slice(mark.length)
            return mark+(line.replace(/^(?:#{1,3}|-|>) /,'')||'Text')
        }).join('\n')
        return {start:from,end:to,result,left:remove?0:mark.length,right:result.length}
    }
    const before=value.slice(0,start).match(/\*{1,3}$/)?.[0].length||0
    const after=value.slice(end).match(/^\*{1,3}/)?.[0].length||0
    const active=before===after && (before===3 || before===mark.length)
    const body=value.slice(start,end)||'Text'
    if(active){
        const result=body.split('\n').map((line,i,lines)=>{
            if(i && line.startsWith(mark))line=line.slice(mark.length)
            if(i<lines.length-1 && line.endsWith(mark))line=line.slice(0,-mark.length)
            return line
        }).join('\n')
        return {start:start-mark.length,end:end+mark.length,result,left:0,right:result.length}
    }
    const result=body.split('\n').map(line=>line?mark+line+mark:line).join('\n')
    return {start,end,result,left:body.startsWith('\n')?0:mark.length,
        right:result.length-(body.endsWith('\n')?0:mark.length)}
}

function noteToolbar(text,renderPreview){
    const bar=el('div',null,'actions note-toolbar')
    bar.setAttribute('role','toolbar')
    bar.setAttribute('aria-label','Text formatting')
    const help=el('small','Ctrl or ⌘ + B for bold, I for italic, Enter for preview. Alt + F10 focuses the toolbar. Use arrow keys to move.')
    help.id='format-help'
    text.setAttribute('aria-describedby',help.id)
    text.setAttribute('aria-keyshortcuts','Alt+F10')
    text.parentElement.before(bar,help)
    const preview=el('section',null,'note-preview')
    preview.id='body-preview'
    preview.tabIndex=0
    preview.hidden=true
    preview.setAttribute('aria-label','Body preview')
    text.parentElement.after(preview)
    const format=mark=>{
        const edit=formatRange(text.value,text.selectionStart,text.selectionEnd,mark)
        if(!edit){
            $('problem').textContent='Select text without image markers to apply formatting.'
            text.focus()
            return
        }
        text.setRangeText(edit.result,edit.start,edit.end,'select')
        text.setSelectionRange(edit.start+edit.left,edit.start+edit.right)
        text.dispatchEvent(new Event('input',{bubbles:true}))
        text.focus()
    }
    const tools=[]
    for(const [name,mark,symbol,key] of [['Heading','## ','H'],['Bold','**','B','B'],['Italic','*','I','I'],['List','- ','• ≡'],['Callout','> ','❝']]){
        const tool=button(symbol,()=>format(mark))
        tool.title=key?name+' (Ctrl or ⌘ + '+key+')':name
        tool.setAttribute('aria-label',name)
        if(key)tool.setAttribute('aria-keyshortcuts','Control+'+key+' Meta+'+key)
        tools.push(tool)
    }
    let cursor=0
    function select(index){
        cursor=index
        tools.forEach((tool,i)=>tool.tabIndex=i===index?0:-1)
    }
    const show=active=>{
        preview.replaceChildren()
        text.parentElement.hidden=active
        preview.hidden=!active
        toggle.textContent=active?'Edit':'Preview'
        toggle.setAttribute('aria-expanded',String(active))
        for(const tool of tools)if(tool!==toggle)tool.disabled=active
        if(active){
            select(tools.length-1)
            preview.append(el('small','Body preview · excludes secret blocks'))
            renderPreview(preview)
            preview.focus()
        }else{
            select(0)
            text.focus()
        }
    }
    const toggle=button(tr('Preview'),()=>show(preview.hidden))
    toggle.setAttribute('aria-keyshortcuts','Control+Enter Meta+Enter')
    toggle.setAttribute('aria-controls',preview.id)
    toggle.setAttribute('aria-expanded','false')
    tools.push(toggle)
    bar.append(...tools)
    select(0)
    tools.forEach((tool,i)=>tool.onfocus=()=>select(i))
    bar.onkeydown=e=>{
        if(e.key==='Escape'){
            e.preventDefault()
            show(false)
            return
        }
        const n=tools.length
        const target={ArrowLeft:(cursor+n-1)%n, ArrowRight:(cursor+1)%n,Home:0,End:n-1}[e.key]
        if(typeof target!=='number')return
        e.preventDefault()
        if(preview.hidden)tools[target].focus()
    }
    text.onkeydown=preview.onkeydown=e=>{
        if(e.isComposing || e.shiftKey)return
        if(e.altKey && e.key==='F10'){
            e.preventDefault()
            tools[cursor].focus()
            return
        }
        if(e.altKey || !(e.ctrlKey||e.metaKey))return
        const key=e.key.toLowerCase()
        if(key==='enter'){
            e.preventDefault()
            if(!e.repeat)show(preview.hidden)
        }else if(preview.hidden && (key==='b'||key==='i')){
            e.preventDefault()
            if(!e.repeat)format(key==='b'?'**':'*')
        }
    }
    return {
        editing(){
            if(preview.hidden)return true
            show(false)
            return false
        }
    }
}

function watchDraft(editor,tools){
    editor.tools=tools
    editor.revision=0
    $('draft').oninput=()=>editor.revision++
    const unload=event=>{
        if(editor===materialEditor && editor.revision && !editor.saved && $('popup').open){
            event.preventDefault()
            event.returnValue=true
        }
    }
    window.addEventListener('beforeunload',unload)
    $('popup').addEventListener('close',()=>window.removeEventListener('beforeunload',unload),{once:true})
}

function noteFields(item,text,entries,path,valid){
    const panel=el('section',null,'note-fields')
    text.parentElement.after(panel)
    const tools=noteToolbar(text,preview=>{
        if(panel.hidden){
            preview.append(noteProse(text.value))
            return
        }
        const active=()=>valid() && !preview.hidden
        const file=image.files[0]
        if(file || (item?.has_image && !remove.checked))preview.append(picture(path,item,null,active,file))
        preview.append(noteProse(text.value,gallery.snapshot(),entry=>{
            if(!entry.file && !item?.images?.some(i=>i.id===entry.id))return el('small','Choose a PNG to preview this illustration.')
            return picture(path,item,entry,active,entry.file)
        }))
    })
    const field=(title,input)=>{
        const label=el('label',title)
        label.append(input)
        panel.append(label)
        return input
    }
    const tags=field(tr('Tags, separated by commas'),el('input'))
    tags.value=(item?.tags||[]).join(', ')
    const image=field('Cover PNG · up to 2048 × 2048 and 512 KiB',el('input'))
    image.type='file'
    image.accept='image/png'
    const remove=el('input')
    remove.type='checkbox'
    if(item?.has_image)field('Remove current image',remove)
    const extras=el('div')
    const gallery=illustrationEditor(extras,text,item,path,valid)
    const related=new Set(item?.related||[])
    const picker=el('details')
    picker.append(el('summary','Related entries'))
    for(const entry of entries.filter(o=>o.id!==item?.id)){
        const label=el('label',entry.title)
        const box=el('input')
        box.type='checkbox'
        box.checked=related.has(entry.id)
        box.onchange=()=>box.checked?related.add(entry.id):related.delete(entry.id)
        label.prepend(box)
        picker.append(label)
    }
    if(picker.children.length>1)panel.append(picker)
    const gm=effectiveRole()==='gm'
    const blocks=new Map()
    if(gm){
        const group=block(extras,'secret-fields')
        function appendSecret({id=uid(),text='',revealed=false}={}){
            const box=block(group,'note-secret')
            const input=el('textarea')
            input.value=text
            input.required=true
            input.setAttribute('aria-label',tr('Secret block'))
            blocks.set(id,input)
            box.append(el('strong',tr('Secret block')),el('p',revealed?'Visible to readers until edited':'Hidden from players','muted'),input,
                button(tr('Remove'),()=>{
                    blocks.delete(id)
                    box.remove()
                    group.dispatchEvent(new Event('input',{bubbles:true}))
                }))
        }
        for(const secret of item?.secrets||[])appendSecret(secret)
        extras.append(button(tr('Add secret block'),()=>{
            appendSecret()
            group.dispatchEvent(new Event('input',{bubbles:true}))
            group.lastElementChild.querySelector('textarea').focus()
        }),el('small',' New or edited secrets start hidden.'))
    }
    panel.append(extras)
    return {panel,tools,setKnowledge(knowledge){
        extras.hidden=knowledge
        for(const field of extras.querySelectorAll('input,textarea'))field.disabled=knowledge
    },async value(){
        const file=image.files[0]
        const fields={
            tags:[...new Set(tags.value.split(',').map(t=>t.trim()).filter(Boolean))],
            related:[...related],png:remove.checked?'':undefined,
            secrets:gm?Array.from(blocks,([id,input])=>({id,text:input.value})):undefined,
            images:[]
        }
        if(file && remove.checked)throw Error('Either replace the cover or remove it.')
        if(file)fields.png=(await notebookPng(file)).png
        if(extras.hidden){
            if(blocks.size || gallery.snapshot().length)throw Error(tr('Remove secret blocks and inline illustrations before switching to Knowledge.'))
            delete fields.secrets
            if(item?.has_image)fields.reviewed_cover=true
            return fields
        }
        const illustrations=gallery.snapshot()
        for(const entry of illustrations){
            if(!entry.file && !item?.images?.some(i=>i.id===entry.id))throw Error('Choose a PNG for each new illustration.')
            const alt=illustrationLabel(entry.alt)
            const png=entry.file?(await notebookPng(entry.file)).png:undefined
            fields.images.push({id:entry.id,alt,png})
        }
        return fields
    }}
}

// Only title and public text cross this boundary. Never clone a whole material
// into a patch, even when the author has GM access.
// Mark changed words once per review. Keep both texts intact, including
// delimiters. Limit the alignment matrix and number of generated DOM nodes.
function compareWords(before, after) {
    const left=el('p'), right=el('p')
    if(before===after)return [el('p',before),el('p',after)]
    const band=()=>[left,right].map((p,i)=>{
        p.append(el(i?'ins':'del',i?after:before))
        return p
    })
    if(before.length+after.length>131072)return band()
    const words=s=>s.match(/\S*\s|\S+$/gu)||[]
    const a=words(before), b=words(after)
    let start=0, endA=a.length, endB=b.length
    while(start<endA && a[start]===b[start])start++
    while(endA>start && endB>start && a[endA-1]===b[endB-1]){endA--;endB--}
    const w=endB-start+1, h=endA-start+1
    const unchanged=s=>{if(s){left.append(s);right.append(s)}}
    unchanged(a.slice(0,start).join(''))
    const mark=(fromA,fromB,i,j)=>{
        if(i>fromA)left.append(el('del',a.slice(fromA,i).join('')))
        if(j>fromB)right.append(el('ins',b.slice(fromB,j).join('')))
    }
    if(Math.max(w,h)>257){
        mark(start,start,endA,endB)
    }else{
        const score=new Uint16Array(w*h)
        for(let i=endA-1;i>=start;i--)for(let j=endB-1;j>=start;j--){
            const k=(i-start)*w+j-start
            score[k]=a[i]===b[j]?1+score[k+w+1]:Math.max(score[k+w],score[k+1])
        }
        let i=start,j=start,fromA=i,fromB=j
        while(i<endA && j<endB){
            const k=(i-start)*w+j-start
            if(a[i]===b[j]){
                mark(fromA,fromB,i,j)
                unchanged(a[i])
                fromA=++i
                fromB=++j
            }else if(score[k+w]>=score[k+1])i++
            else j++
        }
        mark(fromA,fromB,endA,endB)
    }
    unchanged(a.slice(endA).join(''))
    return [left,right]
}

function proposalPatch(item, title, text) {
    const patch={base:item.version,action:'propose'}
    if(item.title!==title)patch.title=title
    if(item.text!==text)patch.text=text
    return patch
}
// A review count is opt-in, version-scoped and independent of proposal text.
// Keep at most one request in flight. Closing or hiding a tab ends the lease.
function reviewPresence(review, endpoint, base) {
    const popup=$('popup'), control=el('div',null,'actions')
    const status=el('small','Join the count for this version. Others see numbers only.','muted')
    status.setAttribute('role','status')
    const session=accountNumber
    let lease, timer, renewing, closed=false
    const valid=()=>!closed && session===accountNumber && materialEditor===review &&
        popup.open && selected && review.path===materialsPath() && review.role===effectiveRole()
    const toggle=button(tr('Review together'),async()=>{
        if(lease)return leave()
        if(!valid() || document.hidden)return
        lease=uid()
        toggle.textContent='Leave review count'
        toggle.setAttribute('aria-pressed','true')
        await renew(lease)
    })
    toggle.setAttribute('aria-pressed','false')
    control.append(toggle,status)
    $('draft').before(control)
    async function leave(){
        clearTimeout(timer)
        if(!lease)return
        const old=lease
        lease=null
        toggle.setAttribute('aria-pressed','false')
        toggle.textContent='Review together'
        status.textContent='Stopped. The count may take up to 45 seconds to update.'
        // A delayed join cannot reinstate presence after a successful leave.
        await renewing?.catch(()=>{})
        if(session===accountNumber){
            await request(endpoint,'PUT',{base,lease:old,active:false},{signal:AbortSignal.timeout(7000)}).catch(()=>{})
        }
    }
    async function renew(id){
        if(!valid())return dispose()
        if(document.hidden)return leave()
        try{
            renewing=request(endpoint,'PUT',{base,lease:id,active:true},{signal:AbortSignal.timeout(7000)})
            const {others}=await renewing
            if(lease!==id || !valid())return
            status.textContent=others===0?'Only you are in this review.':
                others===1?'One other person is reviewing.':others+' other people are reviewing.'
            timer=setTimeout(()=>renew(id),15000)
        }catch{
            if(lease!==id || !valid())return
            leave()
            status.textContent='Review count unavailable. You can continue editing.'
        }
    }
    function hide(){if(document.hidden)leave()}
    function dispose(){
        closed=true
        leave()
        document.removeEventListener('visibilitychange',hide)
        popup.removeEventListener('close',dispose)
        control.remove()
    }
    document.addEventListener('visibilitychange',hide)
    popup.addEventListener('close',dispose)
    return dispose
}

async function materialReview(path,item){
    if(!selected || path!==materialsPath())return
    const endpoint=path+'/'+item.id+'/review'
    const owner=item.author===workspace.user_id
    const popup=$('popup'), form=$('draft')
    let sequence=0, busy=false, pending=null
    const review={path,id:item.id,role:effectiveRole(),author:item.author,onRefresh:current=>{
        if(current.version!==item.version){
            review.stopPresence?.()
            sequence++
            if(owner){
                form.replaceChildren()
                $('problem').textContent='The material changed. Reopen Review & history.'
            }else{
                $('problem').textContent='The material changed. Copy your draft and reopen Suggest changes.'
                form.querySelectorAll('button').forEach(b=>b.disabled=true)
            }
        }else if(owner && !pending && !busy && current.pending_edits!==review.pendingCount){
            const refresh=form.querySelector('[data-refresh-proposals]')
            if(refresh)refresh.hidden=false
        }else if(pending && !busy){
            const ticket=sequence
            request(endpoint+'?base='+item.version).then(info=>{
                if(active(ticket)&&pending?.some(id=>!info.proposals.some(p=>p.id===id))){
                    form.replaceChildren()
                    return list()
                }
            }).catch(e=>{if(active(ticket)){form.replaceChildren();report(e)}})
        }
    }}
    materialEditor=review
    const active=ticket=>sequence===ticket && materialEditor===review && popup.open && selected && path===materialsPath()
    $('heading').textContent=item.title
    $('problem').textContent=''
    form.onsubmit=e=>e.preventDefault()
    form.replaceChildren()
    popup.showModal()
    async function send(body,ticket){
        if(busy || !active(ticket))return
        busy=true
        try{
            await request(endpoint,'PUT',{base:item.version,...body})
            if(materialEditor===review && popup.open){
                popup.close()
                await draw()
            }
        }finally{busy=false}
    }
    async function list(before){
        pending=null
        const ticket=++sequence
        const info=await request(endpoint+'?base='+item.version+(before?'&before='+before:''))
        if(!active(ticket))return
        form.replaceChildren(el('small','Version '+item.version+' · '+item.visibility))
        if(!owner && !info.proposals.length){
            const title=el('input'), body=el('textarea')
            title.maxLength=240
            title.value=item.title
            body.value=item.text
            const fields=[['Title',title],['Text',body]]
            for(const [name,input] of fields){
                const label=el('label',name)
                label.append(input)
                form.append(label)
            }
            const tools=noteToolbar(body,preview=>{
                preview.append(noteProse(body.value,item.images,entry=>picture(path,item,entry,()=>active(ticket)&&!preview.hidden)))
            })
            watchDraft(review,tools)
            title.focus()
            form.append(el('p','Only the author can publish your suggestions. A new version expires pending suggestions.','muted'))
            form.append(button(tr('Send to author'),()=>{
                if(!tools.editing())return
                const patch=proposalPatch(item,title.value,body.value)
                if(!title.value.trim() || !body.value.trim())throw Error('Title and text are required.')
                if(!patch.title && !patch.text)throw Error('Make a change first.')
                return send(patch,ticket)
            },'primary'))
            return
        }
        if(owner){
            review.pendingCount=info.proposals.length
            const refresh=el('div')
            refresh.append(el('span',tr('Suggestions changed')),actionIcon('refresh',tr('Refresh'),()=>list()))
            refresh.hidden=true
            refresh.dataset.refreshProposals=''
            form.append(refresh)
        }
        form.append(el('h3',owner?'Pending suggestions':'Your pending suggestion'))
        if(!info.proposals.length)form.append(el('small','Nothing pending.'))
        const joint=owner && info.proposals.length>1
        const chosen=new Map()
        const combine=button(tr('Compare together'),()=>{
            if(chosen.size!==2)return
            const [first,second]=chosen.values()
            return compare(first.id,null,first.name+' + '+second.name,second.id)
        })
        if(joint){
            combine.disabled=true
            form.append(el('small','Select two suggestions to combine separate fields or lines.'))
        }
        const boxes=[]
        for(const p of info.proposals){
            const open=button(p.name+' · '+new Date(p.at).toLocaleString(),()=>compare(p.id,null,p.name))
            if(!joint){form.append(open);continue}
            const check=el('input')
            check.type='checkbox'
            check.setAttribute('aria-label','Combine changes from '+p.name)
            boxes.push(check)
            check.onchange=()=>{
                if(check.checked)chosen.set(p.id,p)
                else chosen.delete(p.id)
                combine.disabled=chosen.size!==2
                for(const box of boxes)box.disabled=chosen.size>=2 && !box.checked
            }
            block(form,'actions').append(check,open)
        }
        if(joint)form.append(combine)
        if(owner){
            form.append(el('h3','Private text history'))
            for(const r of info.history){
                const parts=['v'+r.revision,r.at&&new Date(r.at).toLocaleString(),r.name&&'Suggested by '+[r.name,r.also].filter(Boolean).join(' + '),r.restored_from&&'Restored from v'+r.restored_from]
                form.append(button(parts.filter(Boolean).join(' · '),()=>compare(null,r.revision,'v'+r.revision)))
            }
            if(info.history.length===25)form.append(button('Older versions',()=>list(info.history.at(-1).revision)))
            if(before)form.append(button('Newest versions',()=>list()))
        }
    }
    async function compare(proposal,revision,source,second=null){
        pending=proposal?[proposal,second].filter(Boolean):null
        const ticket=++sequence
        $('problem').textContent=''
        const change=await request(endpoint+'?base='+item.version+(proposal?'&proposal='+proposal:'&revision='+revision)+(second?'&alongside='+second:''))
        if(!active(ticket))return
        if(second && (change.pair?.[0]!==proposal || change.pair?.[1]!==second)){
            throw Error('Combined review is unavailable on this server.')
        }
        form.replaceChildren(button('← Back',()=>list()),el('strong','Compare with '+source))
        const fields=[]
        for(const key of ['title','text']){
            if(change[key]==null || change[key]===item[key])continue
            const pair=block(form,'version-pair')
            const [oldText,newText]=compareWords(item[key],change[key])
            for(const [label,value] of [['Current '+key,oldText],[revision?'Previous '+key:'Suggested '+key,newText]]){
                const col=el('div')
                col.append(el('small',label),value)
                pair.append(col)
            }
            if(!owner || second)continue
            const flag=el('input')
            flag.type='checkbox'
            const label=el('label',(revision?'Restore ':'Accept ')+key)
            label.prepend(flag)
            form.append(label)
            fields.push([key,flag])
        }
        if(!owner){
            form.append(button('Withdraw suggestion',()=>send({action:'withdraw',proposal},ticket)))
        }else if(second){
            form.append(el('p','Both suggestions will be published together. Other pending suggestions expire.','muted'))
            form.append(button(tr('Publish together'),async()=>{
                if(await ask('Publish these combined changes to the current audience and clear all pending suggestions?')){
                    return send({action:'combine',pair:[proposal,second]},ticket)
                }
            },'primary'))
        }else if(!fields.length){
            form.append(el('p','The title and text match.'))
        }else{
            form.append(el('p',revision?'Restoring creates a new version. The audience and attachments stay unchanged.':'Unchecked changes will be rejected. Publishing expires all other pending suggestions.','muted'))
            form.append(button(revision?'Restore selected fields':'Review decision',async()=>{
                const selected=fields.filter(([,flag])=>flag.checked).map(([key])=>key)
                if(revision && !selected.length)throw Error('Select a field first.')
                if(!await ask(selected.length?'Publish '+selected.join(' and ')+' to the current audience? All pending suggestions expire.':'Reject this suggestion?'))return
                return send({...(revision?{action:'restore',revision}:{action:'decide',proposal}),title:selected.includes('title'),text:selected.includes('text')},ticket)
            },'primary'))
        }
    }
    await list()
    if(item.visibility!=='private' && active(sequence)){
        review.stopPresence=reviewPresence(review,endpoint+'/presence',item.version)
    }
}
