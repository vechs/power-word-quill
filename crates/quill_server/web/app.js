const $ = id => document.getElementById(id)
const el = (tag, text, cls) => {
    const node = document.createElement(tag)
    if (text != null) node.textContent = text
    if (cls) node.className = cls
    return node
}
const token = () => sessionStorage.getItem('pwq.token')
const uid = () => crypto.randomUUID()
let refreshNumber=0, accountNumber=0
let workspace, catalog, selected, socket, tab = 'Transcript', generation = 0, timer, playing
const root = () => '/workspaces/' + workspace.id
const sessionPath = () => root() + '/sessions/' + selected.id
const materialsPath = () => root() + '/campaigns/' + selected.campaign_id + '/materials'
const editor = () => ['owner','gm','editor'].includes(workspace.role)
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
    refreshNumber++
    accountNumber++
    sessionStorage.removeItem('pwq.token')
    clearTimeout(timer)
    socket?.close()
    socket = null
    generation++
    workspace = catalog = selected = null
    $('popup').close()
    for (const id of ['view','workspace','draft','sessions']) $(id).replaceChildren()
    $('library').hidden = $('account').hidden = true
    $('gate').hidden = false
    stopAudio()
}
async function request(path, method='GET', body, options={}) {
    const headers = new Headers(options.headers)
    const secret = token()
    if (secret) headers.set('Authorization','Bearer '+secret)
    if (body && !(body instanceof Blob)) {
        headers.set('Content-Type','application/json')
        body=JSON.stringify(body)
    }
    const response=await fetch('/api/v1'+path,{method,body,headers,mode:'same-origin',redirect:'error',credentials:'same-origin',cache:'no-store'})
    if(secret!==token()) throw Error('Your session changed.')
    if(response.status===401 && secret) reset()
    if(!response.ok) throw Error((await response.json().catch(()=>({}))).error || 'Request failed ('+response.status+')')
    if(options.blob) return response.blob()
    return response.status===204 ? null : response.json()
}
$('login').onsubmit = async event => {
    event.preventDefault()
    notice('')
    try {
        const values = Object.fromEntries(new FormData(event.target))
        const {token} = await request('/'+event.submitter.value, 'POST',values)
        sessionStorage.setItem('pwq.token',token)
        event.target.reset()
        await start()
    } catch(e) {report(e)}
}
$('logout').onclick=async()=>{try{await request('/logout','POST')}catch(e){report(e)}finally{reset()}}
$('close').onclick=()=>$('popup').close()
$('popup').onclose=()=>{$('draft').replaceChildren(); $('problem').textContent=''}
function modal(title, action, save) {
    $('heading').textContent = title
    const form = $('draft')
    form.replaceChildren()
    $('problem').textContent=''
    const submit = el('button',action,'primary')
    form.append(submit)
    form.onsubmit = async e => {
        e.preventDefault()
        submit.disabled = true
        try {
            const result = await save()
            if(result!==false) $('popup').close()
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
async function start(preferred) {
    const epoch=++accountNumber
    const spaces=await request('/workspaces')
    if(epoch!==accountNumber)return
    $('gate').hidden=true
    $('library').hidden=$('account').hidden=false
    $('workspace').replaceChildren(...spaces.map(w=>new Option(w.name,w.id)))
    $('workspace').onchange=()=>switchTo(spaces[$('workspace').selectedIndex]).catch(report)
    await switchTo(spaces.find(w=>w.id===preferred) || spaces[0])
}
async function switchTo(space) {
    refreshNumber++
    accountNumber++
    generation++
    stopAudio()
    clearTimeout(timer)
    socket?.close()
    socket=null
    workspace=space
    selected=catalog=null
    $('filter').value=''
    $('sessions').replaceChildren()
    $('view').replaceChildren()
    tab='Transcript'
    if(!space) return settings()
    $('workspace').value=space.id
    connect()
    await refresh()
}
function connect() {
    const ws = new WebSocket((location.protocol==='https:'?'wss:':'ws:')+'//'+location.host+'/api/v1/events')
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
async function refresh(){
    const space=workspace, ticket=++refreshNumber
    let next
    try {next=await request(root()+'/catalog')} catch(e) {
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
    catalog=next
    const old=selected
    selected=catalog.sessions.find(s=>s.id===old?.id)||catalog.sessions[0]
    renderSessions()
    if(tab==='Settings')return
    if(!selected) {
        generation++
        stopAudio()
        $('view').replaceChildren(el('h1','Your library is ready'),el('p','Create a device token in Settings and connect your desktop to publish a campaign.','card'))
    } else if(old?.id!==selected.id||old?.revision!==selected.revision||tab==='Materials'||tab==='Jobs')await draw()
}
function renderSessions(){
    const nav=$('sessions')
    nav.replaceChildren()
    const filter=$('filter').value.trim().toLowerCase()
    const groups=new Map()
    for(const s of catalog.sessions){
        if(!(s.name+' '+s.campaign).toLowerCase().includes(filter))continue
        if(!groups.has(s.campaign_id))groups.set(s.campaign_id,[])
        groups.get(s.campaign_id).push(s)
    }
    for(const group of groups.values()){
        nav.append(el('h3',group[0].campaign))
        for(const s of group){
            const b=button(s.name,()=>{selected=s;tab='Transcript';renderSessions();return draw()},s.id===selected?.id?'active':'')
            if(s.live)b.append(el('small','Live'))
            nav.append(b)
        }
    }
}
$('filter').oninput=()=>{if(catalog)renderSessions()}
$('manage').onclick=()=>settings().catch(report)
function stopAudio(){
    if(playing){playing.pause();URL.revokeObjectURL(playing.src);playing.removeAttribute('src');playing=null}
}
const editorAvailable = fetch('/editor/index.html', {method:'HEAD'}).then(r=>r.ok).catch(()=>false)
async function draw(focusLine){
    if(!selected)return
    const epoch=++generation, path=sessionPath()
    const page=el('div')
    const previous=$('view').querySelector('input[type=search]')
    const preserve=previous && previous.dataset.path===path+tab && !focusLine
    const focused=preserve && previous===document.activeElement
    page.append(el('p',selected.campaign,'kicker'),el('h1',selected.name))
    const tabs=block(page,'actions')
    for(const t of ['Transcript','Materials','Audio','Jobs']){
        tabs.append(button(t,()=>{tab=t;return draw()},tab===t?'active':''))
    }
    const [cid,sid]=selected.id.split('/')
    if(await editorAvailable) tabs.append(link('Open editor','/editor/?'+new URLSearchParams({workspace:workspace.id,campaign:cid,session:sid})))
    const data=await request(path)
    if(epoch!==generation)return
    if(tab==='Transcript') transcript(page,data,path,focusLine)
    if(tab==='Materials')await materials(page,data)
    if(tab==='Audio')await recordings(page,path)
    if(tab==='Jobs')await jobs(page,path,data.version)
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
    const search=el('input')
    search.placeholder='Find dialogue, speakers or actors'
    search.type='search'
    const list=el('div')
    page.append(search,list)
    let visible=focusLine ? Math.max(100, data.lines.findIndex(l=>l.id===focusLine)+1) : 100
    function render(){
        const q=search.value.toLowerCase()
        list.replaceChildren()
        let n=0
        for(const l of data.lines){
            if(![l.text,l.speaker,l.actor,l.tag].join(' ').toLowerCase().includes(q))continue
            if(++n>visible){
                const more=button('Show more',()=>{visible+=100;render()})
                more.dataset.more='true'
                list.append(more)
                break
            }
            const row=el('article')
            row.id='line-'+l.id
            const head=block(row)
            head.append(el('strong',[l.speaker,l.actor].filter(Boolean).join(' · ')),el('small',l.time+' · '+l.tag))
            const editable=editor()&&!l.foundry&&l.source!=='Foundry'
            if(editable){
                head.append(button('Edit',()=>editLine(l,path,data.version)))
                if(l.text.trim())head.append(button('Highlight',()=>highlight(l,path,data.version)))
            }
            if(workspace.role!=='viewer')head.append(button('Add note',()=>materialForm(data,undefined,l)))
            row.append(el('p',l.text))
            for(const note of l.notes){
                const line=block(row)
                line.append(el('mark',note.text),el('small',swatch(note.colour)))
                if(editable)line.append(button('Edit highlight',()=>highlight(l,path,data.version,note)))
            }
            list.append(row)
        }
        if(!n)list.append(el('p','No matching lines.','card'))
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
    const add=modal(existing?'Edit shared highlight':'Highlight this line','Save highlight',async()=>{
        const item={...existing,id:existing?.id||uid(),text:text.value.trim(),colour:Number(colour.value)}
        if(!item.text)throw Error('Enter highlight text.')
        await save(existing ? line.notes.map(n=>n===existing?item:n) : [...line.notes,item])
    })
    const text=add('Highlight visible to session readers',existing?.text||line.text,'textarea')
    text.required=true
    const options=Array.from({length:11},(_,n)=>[swatch(n),String(n)])
    const colour=add('Sticky note colour',existing?.colour||0,'select',options)
    if(existing)$('draft').append(button('Remove highlight',async()=>{
        if(confirm('Remove this shared highlight?')){
            await save(line.notes.filter(n=>n!==existing))
            $('popup').close()
        }
    }))
}
function editLine(line,path,version){
    const add=modal('Edit transcript','Save changes',async()=>{
        await request(path+'/edit','POST',{base:version,operation_id:uid(),changes:[{id:line.id,speaker:speaker.value,actor:actor.value||null,text:text.value,tag:tag.value}]})
        await refresh()
    })
    const speaker=add('Speaker',line.speaker)
    const actor=add('Actor',line.actor)
    const tag=add('Tag',line.tag,'select',['ic','ooc','narration','rules','table','unclassified'])
    const text=add('Dialogue',line.text,'textarea')
}

async function materials(page,data) {
    const path=materialsPath()
    const items=await request(path)
    if(workspace.role!=='viewer')page.append(button('New material',()=>materialForm(data), 'primary'))
    if(!items.length)page.append(el('p','Add a personal note, share a handout or link a claim to the line where you heard it.','card'))
    const filter=el('input')
    filter.type='search'
    filter.placeholder='Find handouts, notes and knowledge'
    filter.setAttribute('aria-label',filter.placeholder)
    const cards=[]
    if(items.length)page.append(filter)
    for(const item of items){
        const card=el('article')
        cards.push([card,[item.kind,item.title,item.text,item.status,item.visibility].join(' ').toLowerCase()])
        card.append(el('small',[item.kind,item.visibility,item.status].filter(Boolean).join(' · ')),el('h3',item.title),el('p',item.text))
        const actions=block(card,'actions')
        if(item.has_image) {
            const image=el('img')
            image.alt=item.title
            image.style.maxWidth='100%'
            const show=button('View image',async()=>{
                const png=await request(path+'/'+item.id+'/image?base='+item.version)
                if(!card.isConnected || path!==materialsPath())return
                image.src='data:image/png;base64,'+png
                show.remove()
                card.append(image)
            })
            actions.append(show)
        }
        if(item.session)actions.append(button('Source · '+item.time,async()=>{
            selected=catalog.sessions.find(s=>s.id===item.session||s.id===data.campaign_id+'/'+item.session) || selected
            if(!selected.id.endsWith('/'+item.session))throw Error('Source no longer available.')
            tab='Transcript'
            renderSessions()
            await draw(item.line)
        }))
        if(item.author===workspace.user_id&&workspace.role!=='viewer'){
            if(item.visibility!=='private')actions.append(button('Stop sharing',async()=>{
                if(confirm('Make this material private again?')){
                    await request(path+'/'+item.id+'/unshare','PUT',{base:item.version})
                    await draw()
                }
            }))
            actions.append(button('Edit',()=>materialForm(data,item)),button('Remove',async()=>{
                if(confirm('Remove this material for everyone who can see it?')){
                    await request(path+'/'+item.id+'?base='+item.version,'DELETE')
                    await draw()
                }
            }))
        }
        page.append(card)
    }
    const empty=el('p','No matching materials.')
    empty.hidden=true
    page.append(empty)
    filter.oninput=()=>{
        const q=filter.value.trim().toLowerCase()
        for(const [card,index] of cards)card.hidden=!index.includes(q)
        empty.hidden=cards.some(([card])=>!card.hidden)
    }
}
async function materialForm(data,item,line){
    const path=materialsPath()
    const members=await request(root()+'/members')
    if(path!==materialsPath())return
    const add=modal(item?'Edit material':'New material','Save material',async()=>{
        const selectedIds=[...people.querySelectorAll('input:checked')].map(box=>box.value)
        const quote=source.value
        await request(path+'/'+(item?.id||uid()),'PUT',{
            title:title.value,text:text.value,kind:kind.value,visibility:audience.value,base:item?.version||0,
            recipients:audience.value==='selected'?selectedIds:[],status:status.value,
            source_version:quote && (quote!==item?.line || item.session===data.id) ? data.version : undefined,
            session:quote?(quote===item?.line?item.session:data.id):null,line:quote||null
        })
        tab='Materials'
        await draw()
    })
    const kinds=['note','knowledge']
    if(editor())kinds.push('handout')
    const kind=add('Type',item?.kind||'note','select',kinds)
    kind.disabled=!!item
    const title=add('Title',item?.title)
    const text=add('Text',item?.text,'textarea')
    title.required=text.required=true
    const statuses=['unverified','theory','statement','contradiction']
    if(editor())statuses.push('confirmed')
    const status=add('Claim status',item?.status||'unverified','select',statuses)
    const options=[['No source',''],...data.lines.map(l=>[l.time+' · '+l.speaker+' · '+l.text.slice(0,55),l.id])]
    if(item?.line&&item.session!==data.id)options.push(['Original source · '+item.time,item.line])
    const source=add('Source transcript',item?.line||line?.id||'','select',options)
    kind.onchange=()=>{status.parentElement.hidden=kind.value!=='knowledge';source.required=kind.value==='knowledge'}
    kind.onchange()
    const choices=[['Only me','private'],['Campaign members','campaign'],['Selected members','selected']]
    if(workspace.role==='gm')choices.push(['GMs','gm'])
    const audience=add('Who can read this?',item?.visibility||'private','select',choices)
    const people=el('fieldset')
    for(const m of members.filter(m=>m.user_id!==workspace.user_id&&(!m.campaign_id||m.campaign_id===data.campaign_id))){
        const label=el('label',m.name)
        const box=el('input')
        box.type='checkbox'
        box.value=m.user_id
        box.checked=item?.recipients.includes(m.user_id)||false
        label.prepend(box)
        people.append(label)
    }
    audience.parentElement.after(people)
    audience.onchange=()=>people.hidden=audience.value!=='selected'
    audience.onchange()
}
async function recordings(page,path){
    const tracks=await request(path+'/audio')
    if(editor()){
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
            if(previous&&!confirm('Replace this track?'))return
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
    audio.controls=true
    page.append(audio)
    for(const t of tracks){
        const row=block(page,'row card')
        row.append(el('strong',t.track),el('small',(t.size/1048576).toFixed(1)+' MB'),button('Play',async()=>{
            const url=path+'/audio/'+encodeURIComponent(t.track)
            await request(url+'/listen','POST')
            if(!audio.isConnected)return
            stopAudio()
            playing=audio
            audio.src='/api/v1'+url
            await audio.play()
        }))
    }
}
async function jobs(page,path,version){
    if(editor()){
        const tracks=await request(path+'/audio')
        page.append(button('Submit a job',()=>{
            const add=modal('Send to a registered worker','Submit',async()=>{
                await request(path+'/jobs','POST',kind.value==='llm'?{kind:'llm',prompt:prompt.value,version}:{kind:kind.value,track:track.value,upload_id:tracks[track.selectedIndex].upload_id,version})
                await draw()
            })
            const kind=add('Task',tracks.length?'whisper':'llm','select',tracks.length?['whisper','rewhisper','llm']:['llm'])
            const track=add('Recording',tracks[0]?.track,'select',tracks.map(t=>t.track))
            const prompt=add('Prompt sent to the worker','','textarea')
            kind.onchange=()=>{track.parentElement.hidden=kind.value==='llm';prompt.parentElement.hidden=kind.value!=='llm'}
            kind.onchange()
        },'primary'))
    }
    page.append(el('p','Only you can see your results. Review them before editing the transcript.','muted'))
    for(const job of await request(path+'/jobs')){
        const card=el('article')
        card.append(el('strong',[job.kind,job.track,job.status,'Revision '+job.version].filter(Boolean).join(' · ')))
        if(job.result)card.append(el('p',typeof job.result==='string'?job.result:JSON.stringify(job.result,null,2)))
        card.append(button('Cancel or remove',async()=>{if(confirm('Remove this job and its result?')){
            await request(path+'/jobs/'+job.id,'DELETE')
            await draw()
        }}))
        page.append(card)
    }
}
async function settings(){
    tab='Settings'
    const epoch=++generation
    stopAudio()
    const view=el('div')
    const path=workspace&&root()
    view.append(el('h1','Settings'),el('h3','Devices'))
    const devices=await request('/devices')
    view.append(button('New device token',()=>{
        const add=modal('Connect a device','Create token',async()=>{
            const result=await request('/devices','POST',{label:label.value})
            showKey('Device token',result.token)
            await settings()
            return false
        })
        const label=add('Device name')
        label.required=true
    },'primary'))
    for(const d of devices){
        const row=block(view,'row card')
        row.append(el('strong',d.label+(d.current?' · Current':'')),el('small','Expires '+new Date(d.expires).toLocaleDateString()))
        if(!d.current)row.append(button('Revoke',async()=>{await request('/devices/'+d.id,'DELETE');await settings()}))
    }
    const {enabled,linked}=await request('/oauth/providers')
    const providers=[...new Set([...enabled,...linked])]
    if(providers.length){
        view.append(el('h3','Sign in to the app'),el('p','Link an identity you control. Unlinking stops new sign-ins. Revoke existing devices above.'))
        for(const key of providers){
            const name=({discord:'Discord',google:'Google',facebook:'Facebook',oidc:'Single sign-on'})[key]
            const active=linked.includes(key)
            block(view,'row card').append(el('strong',name),button(active?'Unlink':'Link',async()=>{
                if(!confirm((active?'Unlink ':'Link ')+name+' for this account?'))return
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
                const result=await request(join?'/join':'/workspaces','POST',{[join?'invitation':'name']:input.value})
                tab='Transcript'
                await start(result.id)
            })
            const input=add(join?'Invitation code':'Workspace name')
            input.required=true
        }))
    }
    if(workspace?.role==='owner'){
        const members=await request(path+'/members')
        view.append(el('h3',workspace.name+' · Members'))
        const users=block(view,'actions')
        users.append(button('Invite member',()=>{
            const add=modal('New invitation','Create invitation',async()=>{
                const result=await request(path+'/invitations','POST',{role:role.value,campaign_id:campaign.value||null})
                showKey('Single-use invitation · 24 hours',result.invitation)
                return false
            })
            const role=add('Role','viewer','select',['viewer','player','editor','gm'])
            const campaigns=[...new Map(catalog.sessions.map(s=>[s.campaign_id,s.campaign])).entries()].map(([id,name])=>[name,id])
            const campaign=add('Scope',campaigns[0]?.[1]||'','select',[...campaigns,['All current and future campaigns','']])
        }),button('Expire all invitations',async()=>{await request(path+'/invitations','DELETE');notice('Unused invitations expired.')}))
        for(const m of members){
            const row=block(view,'row card')
            row.append(el('strong',m.name),el('span',m.role+' · '+(m.campaign_id?(catalog.sessions.find(s=>s.campaign_id===m.campaign_id)?.campaign||'One campaign'):'All campaigns')))
            if(m.role!=='owner')row.append(button('Remove',async()=>{if(confirm('Remove this member from the workspace?')){
                await request(path+'/members/'+m.user_id,'DELETE');await settings()
            }}))
        }
        view.append(el('h3','Workers'),button('Register worker',()=>{
            const add=modal('Register worker','Create token',async()=>{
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
            row.append(el('strong',w.name),el('small',w.capabilities.join(', ')),button('Revoke',async()=>{
                await request(path+'/workers/'+w.id,'DELETE');await settings()
            }))
        }
    }
    if(epoch===generation)$('view').replaceChildren(view)
}
if(token())start().catch(report)
