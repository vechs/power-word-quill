'use strict'
const el=id=>document.getElementById(id)
let key='', idle, view='campaign', generation=0, refreshId=0, snapshot
const dialog=document.querySelector('dialog')
function lock(){
    key=''; generation++; refreshId++; clearTimeout(idle)
    snapshot=null
    catalogue(null)
    plugins([],false)
    el('configuration').open=false
    el('features').replaceChildren()
    el('export').disabled=true
    el('attention').open=false
    el('history').scrollTop=0
    el('trend').open=false
    el('samples').replaceChildren()
    el('refresh').disabled=false
    el('poolHint').hidden=el('stale').hidden=true
    dialog.close()
    el('app').hidden=el('lock').hidden=true
    el('login').hidden=false
    for(const input of document.querySelectorAll('input'))input.value=''
    for(const id of ['notice','details','pools','health','queues','time','status','guidance','title','explain'])el(id).replaceChildren()
}
function activity(){
    clearTimeout(idle)
    if(key)idle=setTimeout(lock,600000)
}
for(const name of ['pointerdown','keydown'])addEventListener(name,activity)
addEventListener('pagehide',lock)
el('lock').onclick=lock
async function send(payload,background=false){
    const ticket=generation
    if(!background)el('notice').textContent=''
    try{
        const r=await fetch('/action',{method:'POST',credentials:'omit',redirect:'error',
            headers:{'Content-Type':'application/json',Authorization:'Bearer '+key},body:JSON.stringify(payload)})
        if(ticket!==generation)return
        if(r.status===403){lock();el('notice').textContent='Check your key and loopback address.';return}
        if(!r.ok){
            if(background)return
            el('notice').textContent=({404:'No matching record.',409:payload.plugin?'Check plugin status before trying again.':'The limit changed. Look up the workspace again.',
                429:'Please wait before trying again.'})[r.status] || 'Request unsuccessful. Refresh before retrying.'
            return
        }
        const body=await r.json()
        if(ticket===generation)return body
    }catch{if(!background&&ticket===generation)el('notice').textContent='Connection interrupted. Check current state before retrying.'}
}
function node(tag,text,style=''){
    const n=document.createElement(tag);n.textContent=text;n.className=style;return n
}
function cards(container,fields){
    container.replaceChildren()
    for(const [label,value] of Object.entries(fields)){
        const card=node('div',label)
        card.append(node('span',typeof value==='number'?value.toLocaleString():value,'number'))
        container.append(card)
    }
}
function glyph(name){
    const icon=el('glyph-'+name).content.firstElementChild.cloneNode(true)
    icon.setAttribute('aria-hidden','true')
    return icon
}
for(const id of ['lock','refresh','export'])el(id).append(glyph(id))
function statusCard(title,current,total,summary,warn=false){
    const card=node('div','')
    card.append(node('span',title))
    const count=node('span',current.toLocaleString(),'number')
    count.append(node('small',' / '+total.toLocaleString()))
    card.append(count,node('small',summary,warn?'warn':''))
    return card
}
function waitingTime({queued,oldest_seconds:seconds}){
    if(!queued)return '—'
    if(seconds<60)return '<1 min'
    if(seconds<3600)return Math.floor(seconds/60)+' min'
    return Math.floor(seconds/3600)+' h '+Math.floor(seconds%3600/60)+' min'
}
function queue(title,stats){
    const section=node('div','')
    const list=node('dl','')
    section.append(node('h3',title),list)
    function item(label,value,warning=false){
        const pair=node('div','')
        pair.append(node('dt',label),node('dd',value.toLocaleString(),warning?'warn':''))
        list.append(pair)
    }
    item('Waiting',stats.queued)
    item('Running',stats.running)
    item('Oldest wait',waitingTime(stats))
    if(stats.scheduled!=null)item('Scheduled',stats.scheduled)
    else item('Overdue',stats.overdue,stats.overdue>0)
    item('Expired leases',stats.expired,stats.expired>0)
    return section
}
// Construct a new, numeric-only projection. Never export the response,
// named pools, support lookups, form values or operator identifiers.
function counts(data){
    const count=value=>Number.isSafeInteger(value)&&value>=0?value:null
    const jobs=source=>({
        waiting:count(source.queued),running:count(source.running),
        oldestSeconds:count(source.oldest_seconds),expired:count(source.expired)
    })
    return {
        captured:new Date().toISOString(),
        database:{connections:count(data.database.connected),capacity:count(data.database.capacity)},
        workers:{recent:count(data.workers),registered:count(data.workers_registered)},
        pools:{ready:data.pools.filter(pool=>pool.ready===true).length,total:data.pools.length},
        inference:{...jobs(data),scheduled:count(data.scheduled)},
        intelligence:{...jobs(data.intelligence),overdue:count(data.intelligence.overdue)}
    }
}
el('export').onclick=()=>{
    if(!key || !snapshot || el('app').hidden || el('export').disabled)return
    const link=document.createElement('a')
    link.download='PWQ-health.json'
    link.href=URL.createObjectURL(new Blob([JSON.stringify(snapshot,null,2)],{type:'application/json'}))
    link.click()
    setTimeout(()=>URL.revokeObjectURL(link.href),1000)
}

function guidance(data,pressure){
    const issues=[]
    if(pressure)issues.push('Writer near capacity. Check idle connections and pool sizes before adding replicas.')
    if(data.pools.some(pool=>!pool.ready))issues.push('Pool unavailable. Check individual readiness probes and the event listener.')
    if(data.queued && !data.workers)issues.push('Jobs waiting without recent workspace workers. Check worker registration and model availability.')
    if(data.queued && data.oldest_seconds>600)issues.push('Jobs waiting over 10 minutes. Check model and hardware requirements.')
    if(data.expired)issues.push('Expired job leases. Check worker health before reviewing campaign cleanup.')
    if(data.intelligence.queued && data.intelligence.oldest_seconds>600)issues.push('Intelligence waiting over 10 minutes. Check provider capacity and worker availability.')
    if(data.intelligence.expired || data.intelligence.overdue)issues.push('Interrupted intelligence runs. Review the affected run before retrying. Campaign cleanup does not restart it.')
    const attention=el('attention')
    const status=el('status')
    if(!status.textContent || !attention.classList.contains('warn') && issues.length)attention.open=issues.length>0
    attention.classList.toggle('warn',issues.length>0)
    status.replaceChildren(glyph(issues.length?'flag':'check'),node('span',issues.length?
        issues.length+' operational '+(issues.length===1?'check':'checks'):'No active warnings'))
    if(!issues.length)issues.push(data.pools.length?'Checks use this snapshot only. Verify individual replica health separately.':'Readiness checks are unavailable until pool probes are configured.')
    el('guidance').replaceChildren(...issues.map(issue=>node('li',issue)))
}

// Keep only the four displayed aggregates. Never retain the response,
// operator lookups, names, keys or health history after locking.
function sample({captured,database,pools,inference,intelligence}){
    const history=el('samples'), viewport=el('history')
    const offset=viewport.scrollTop
    const row=node('tr','')
    const time=new Date(captured).toTimeString().slice(0,8)
    const writer=database.capacity && database.connections!=null ?
        Math.round(database.connections*100/database.capacity)+'%' : '—'
    const waiting=inference.waiting==null || intelligence.waiting==null ?
        '—' : inference.waiting+intelligence.waiting
    function reading(value,warning){
        const cell=node('td',value,warning?'warn':'')
        if(warning){
            cell.title=warning
            cell.prepend(glyph('flag'),node('span',warning+'. ','sr'))
        }
        row.append(cell)
    }
    reading(time)
    reading(writer,database.capacity && database.connections>=database.capacity*.9?'Writer near capacity':'')
    reading(pools.total?pools.ready+' / '+pools.total:'—',pools.ready<pools.total?'Pool unavailable':'')
    reading(waiting)
    history.prepend(row)
    while(history.childElementCount>20)history.lastElementChild.remove()
    // Follow live samples at the top, otherwise anchor the row under review.
    if(offset>0)viewport.scrollTop=offset+row.getBoundingClientRect().height
}

let pendingBooks=[]
const reasons={publication:'Publication needs approval',credit:'Missing or ambiguous attribution',
    notice:'Changed or missing licence file',labels:'Unreviewed labels',metadata:'Missing publication or licence',
    embedded:'Mixed embedded sources',unique:'Unique content',reserved:'Reserved term'}
function listBooks(){
    const q=el('catalogue-query').value.toLowerCase().trim()
    const list=el('catalogue-list'), top=list.scrollTop
    const matches=pendingBooks.map(row=>[row.publication,row.license,reasons[row.reason],row.count].join(' · '))
        .filter(label=>label.toLowerCase().includes(q))
    list.replaceChildren(...matches.map(label=>node('p',label)))
    if(!matches.length)list.append(node('p',q?'No matching decisions.':'No pending decisions.'))
    list.scrollTop=top
}
el('catalogue-query').oninput=listBooks
function catalogue(data){
    const section=el('catalogue')
    pendingBooks=data?.pending??[]
    section.hidden=!data
    if(!data){
        section.open=false
        el('catalogue-title').textContent='Game content review'
        el('catalogue-counts').replaceChildren()
        el('catalogue-list').replaceChildren()
        el('catalogue-query').value=''
        return
    }
    const count=pendingBooks.reduce((n,row)=>n+row.count,0)
    el('catalogue-title').textContent='Game content review · '+(data.changes?count+' pending':data.status)
    const c=data.changes
    el('catalogue-counts').textContent=c?
        [data.approved+' approved', c.new+' new', c.changed+' changed', c.removed+' removed', c.unchanged+' unchanged'].join(' · '):
        'No automatic review report available. Check the configured policy and cache.'
    el('catalogue-query').parentElement.hidden=!c
    if(c)listBooks()
    else el('catalogue-list').replaceChildren()
}
function plugins(entries,support){
    const section=el('plugins'),list=el('plugin-list')
    section.hidden=Array.isArray(entries)&&!entries.length
    if(section.hidden)section.open=false
    const prior=document.activeElement?.dataset.plugin
    list.replaceChildren()
    if(!Array.isArray(entries)){
        list.textContent='Status unavailable. Check operator grants and the writer schema.'
        return
    }
    for(const plugin of entries){
        const item=node('div',''),info=node('div','')
        info.append(node('strong',plugin.name+' · '+plugin.version),
            node('small',[plugin.id,plugin.runtime,plugin.state,plugin.pending+' pending',plugin.required?'Required':'Optional'].join(' · ')))
        item.append(info)
        if(support&&plugin.required===false){
            const resume=plugin.state==='paused'
            const action=resume?'Resume':'Pause'
            const button=node('button',action)
            button.dataset.plugin=plugin.id
            button.setAttribute('aria-label',action+' '+plugin.name)
            button.onclick=()=>confirmAction(action+' '+plugin.name+'?',
                resume?'Resume this plugin for all accounts on this instance.':'Pause this optional plugin for all accounts on this instance.',
                {op:resume?'resume-plugin':'pause-plugin',plugin:plugin.id})
            item.append(button)
        }
        list.append(item)
        if(prior===plugin.id)item.querySelector('button')?.focus({preventScroll:true})
    }
}
function health(data){
    plugins(data.plugins,data.support)
    catalogue(data.catalogue)
    const features=el('features')
    features.replaceChildren()
    if(!data.configuration)features.textContent='Supply a redacted server snapshot using PWQ_OPERATOR_CONFIG_REPORT.'
    for(const feature of data.configuration||[]){
        const row=node('div','')
        row.append(node('strong',feature.name),node('span',feature.status))
        if(feature.status==='Incomplete')row.append(node('small','Missing '+feature.missing.join(', ')))
        features.append(row)
    }
    const {connected,capacity}=data.database
    const pressure=connected>=capacity*.9
    const message=connected>=capacity?'Ordinary limit reached':
        pressure?'Near ordinary limit':'PostgreSQL · ordinary slot limit'
    guidance(data,pressure)
    snapshot=counts(data)
    sample(snapshot)
    el('export').disabled=false
    const pg=statusCard('Writer connections',connected,capacity,message,pressure)
    const workers=statusCard('Workspace workers',data.workers,data.workers_registered,
        'Recent / registered · 5 min or live lease')
    el('health').replaceChildren(pg,workers)
    el('queues').replaceChildren(queue('Speech & model jobs',data),queue('Campaign intelligence',data.intelligence))
    el('pools').replaceChildren(...data.pools.map(p=>{
        const chip=node('span',p.name+(p.ready?' · Ready':' · Unavailable'),p.ready?'ready':'warn')
        chip.prepend(glyph(p.ready?'check':'flag'))
        return chip
    }))
    el('poolHint').hidden=!data.pools.some(p=>!p.ready)
    if(!data.pools.length)el('pools').textContent='No readiness probes configured.'
    el('go').disabled=view==='recovery'&&!data.pools.length
    el('time').textContent='Schema '+data.schema+' · Updated '+new Date().toLocaleTimeString()
}
async function refresh(background=false){
    if(background&&(!key||el('app').hidden||document.hidden||dialog.open))return
    if(el('refresh').disabled)return
    const current=generation
    const request=++refreshId
    el('refresh').disabled=true
    const data=await send({op:'overview'},background)
    if(request!==refreshId)return
    el('refresh').disabled=false
    if(current!==generation)return
    el('stale').hidden=!!data
    if(!data){snapshot=null;el('export').disabled=true;return}
    if(!data.database||!data.intelligence){
        lock()
        el('notice').textContent='Reapply deployment/operator.sql on the writer before using this dashboard.'
        return
    }
    if(data.support!==true && !el('tools').hidden){
        reset()
        dialog.close()
        for(const id of ['target','username','workspace'])el(id).value=''
    }
    el('tools').hidden=data.support!==true
    el('login').hidden=true
    el('app').hidden=el('lock').hidden=false
    health(data)
}
el('refresh').onclick=()=>refresh()
setInterval(()=>refresh(true),30000)
document.addEventListener('visibilitychange',()=>refresh(true))
el('login').onsubmit=async e=>{
    e.preventDefault();key=el('key').value;el('key').value='';generation++;activity()
    await refresh()
    if(el('login').hidden===false)key=''
}
function reset(){
    generation++
    el('details').replaceChildren()
    el('notice').textContent=''
}
function select(next){
    reset();view=next
    for(const b of document.querySelectorAll('nav button'))b.setAttribute('aria-pressed',String(b.dataset.view===view))
    for(const [id,show] of Object.entries({workspace:['workspace','campaign'].includes(view),target:['account','campaign'].includes(view),username:view==='recovery'})){
        const input=el(id);input.value='';input.disabled=input.parentElement.hidden=!show
    }
    el('targetLabel').textContent=view==='account'?'Account ID':'Campaign ID'
    el('target').placeholder=view==='account'?'Account UUID':'Campaign UUID'
    el('go').textContent=view==='recovery'?'Request reset':'Look up'
    el('go').disabled=view==='recovery'&&!el('pools').children.length
}
document.querySelectorAll('nav button').forEach(b=>b.onclick=()=>select(b.dataset.view))
select(view)
el('lookup').oninput=reset
function confirmAction(title,warning,payload){
    const ticket=generation
    el('title').textContent=title;el('explain').textContent=warning
    dialog.returnValue=''
    dialog.onclose=async()=>{
        if(ticket!==generation||dialog.returnValue!=='yes')return
        reset()
        const result=await send({...payload,confirm:payload.op})
        if(payload.plugin&&key)await refresh(true)
        if(result){
            el('notice').textContent=payload.op==='recovery'?'Request accepted. Eligible accounts receive a code by email.':
                'Completed. Records affected · '+result.affected
            if(payload.op==='recovery')el('username').value=''
        }
    }
    dialog.showModal()
}
el('lookup').onsubmit=async e=>{
    e.preventDefault();reset()
    const req={op:view}
    for(const id of ['workspace','target','username'])if(!el(id).disabled)req[id]=el(id).value.trim()
    if(view==='recovery')return confirmAction('Request password reset?','Only the verified address on the account can receive a reset code.',req)
    const data=await send(req)
    if(!data)return
    const grid=node('div','','grid'),actions=node('div','','actions')
    el('details').replaceChildren(grid,actions)
    const action=(op,title,warning)=>{
        const b=node('button',title)
        b.onclick=()=>confirmAction(title+'?',warning,{...req,op})
        actions.append(b)
    }
    if(view==='campaign'){
        cards(grid,{Sessions:data.sessions,'Open invites':data.invites,'Reserved bytes':data.reserved_bytes,Waiting:data.queued,Scheduled:data.scheduled,'Expired leases':data.expired})
        if(data.invites)action('invites','Revoke open invites','All current invitation links scoped to this campaign will stop working. Members keep their access.')
        if(data.expired)action('sweep','Resolve expired leases','Process up to 50 expired jobs. Speech with attempts left returns to the queue. Model jobs and exhausted attempts fail without replay.')
    }
    if(view==='account'){
        cards(grid,{'Verified email':data.verified?'Yes':'No',Workspaces:data.workspaces,Devices:data.devices})
        if(data.devices)action('revoke','Sign out all devices','This account will need to sign in again on every device.')
    }
    if(view==='workspace'){
        cards(grid,{Campaigns:data.campaigns,'Reserved bytes':data.reserved_bytes,'Operator limit · bytes':data.limit??'Unlimited'})
        const label=node('label','New recording limit in bytes')
        const input=node('input','')
        Object.assign(input,{type:'number',min:'0',max:'9007199254740991',required:true})
        label.append(input)
        const b=node('button','Set limit')
        b.onclick=()=>{
            if(input.reportValidity())confirmAction('Set workspace limit?', 'Apply '+input.valueAsNumber.toLocaleString()+' bytes to all campaigns in this workspace. Existing recordings will be retained.',{...req,op:'limit',prior:data.limit,cap:input.valueAsNumber})
        }
        actions.append(label,b)
    }
}
