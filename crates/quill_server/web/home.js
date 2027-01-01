// Rebuild from the authorised catalogue and a fresh material projection.
// Do not load dialogue, private device notes, discussion bodies or attachments.
function homeSections(items,sessions,campaign,role){
    const time=item=>Date.parse(item.changed_at)||0
    const sorted=items.filter(item=>!item.local).sort((a,b)=>time(b)-time(a))
    const tagged=(item,key)=>item.tags?.some(tag=>tag.toLowerCase()===key)
    const prep=item=>item.visibility==='gm'||(item.visibility==='private'&&tagged(item,'prep'))
    const journal=sorted.filter(item=>item.kind==='knowledge'&&!prep(item))
    const recap=journal.find(item=>item.category==='Session'&&tagged(item,'recap'))||
        journal.find(item=>item.category==='Session')
    return {
        recap,
        quests:journal.filter(item=>item.category==='Quest'&&item.progress!=='done'),
        notes:sorted.filter(item=>item.kind==='note'&&!prep(item)),
        handouts:sorted.filter(item=>item.kind==='handout'&&!prep(item)),
        preparation:role==='owner'?sorted.filter(prep):[],
        sessions:sessions.filter(session=>!session.notebook&&session.campaign_id===campaign),
    }
}

async function campaignHome(page){
    const epoch=generation, account=accountNumber, path=materialsPath(), role=effectiveRole()
    const current=()=>tab==='Home'&&epoch===generation&&account===accountNumber&&
        selected&&materialsPath()===path&&effectiveRole()===role
    const host=block(page,'campaign-home')
    const heading=block(host,'row')
    heading.append(el('h1',selected.campaign),actionIcon('refresh',tr('Refresh'),()=>current()&&refresh()))
    const body=block(host,'home-sections')
    let serial=0
    const live=id=>catalog.sessions.find(row=>row.campaign_id===selected.campaign_id&&row.id===id)
    function openSession(id){
        if(!current())return
        const session=live(id)
        if(!session)return
        selected=session
        tab=session.access?.transcript!==false?'Transcript':session.access?.audio!==false?'Audio':'Materials'
        renderSessions()
        return draw()
    }
    function openDocument(item){
        if(!current())return
        if(item.kind==='knowledge')return openCampaignKnowledge(item.id)
        unreadPath=null
        openEntry={path,id:item.id}
        tab='Materials'
        return draw()
    }
    function group(label,cls=''){
        const section=el('section',null,('card '+cls).trim())
        section.append(el('h2',label))
        body.append(section)
        return section
    }
    function summary(item){
        const labels=[]
        if(item.category==='Quest')labels.push(questStages()[item.progress||'open'])
        if(item.visibility==='gm')labels.push(tr('GM only'))
        if(item.visibility==='private')labels.push(tr('Only me'))
        if(item.unread)labels.push(tr('Unread')+' · '+item.unread)
        if(item.changed_at && Number.isFinite(Date.parse(item.changed_at)))
            labels.push(new Date(item.changed_at).toLocaleDateString(language))
        return labels.filter(Boolean).join(' · ')
    }
    function row(section,title,details,run){
        const control=button(null,run,'home-link')
        control.append(el('strong',title))
        if(details)control.append(el('small',details))
        section.append(control)
        return control
    }
    function documents(label,items){
        if(!items.length)return
        const section=group(label)
        for(const item of items.slice(0,4)){
            row(section,item.title,summary(item),()=>openDocument(item))
        }
    }
    function render(items){
        body.replaceChildren()
        const sections=homeSections(items,catalog.sessions,selected.campaign_id,role)
        const recap=sections.recap
        if(recap){
            const section=group(tr('Session recap'),'home-recap')
            const link=row(section,recap.title,summary(recap),()=>openDocument(recap))
            const text=recap.text.trim()
            link.append(el('span',text.length>300?text.slice(0,300)+'…':text))
        }
        const recent=group(tr('Sessions'))
        if(!sections.sessions.length)recent.append(el('p',tr('None'),'muted'))
        for(const session of sections.sessions.slice(0,5)){
            const label=session.live?tr('Live'):session.access?.transcript!==false?tr('Transcript'):
                session.access?.audio!==false?tr('Audio'):tr('Notebook')
            row(recent,session.name,label,()=>openSession(session.id))
        }
        documents(tr('Quests'),sections.quests)
        documents(tr('Handouts'),sections.handouts)
        documents(tr('Notes'),sections.notes)
        documents(tr('GM preparation'),sections.preparation)
        if(!items.length){
            const start=group(tr('Knowledge'))
            start.append(button(tr('Journal'),()=>current()&&openCampaignKnowledge()))
        }
    }
    async function load(){
        const ticket=++serial
        try{
            const items=await request(path)
            if(current()&&ticket===serial)render(items)
        }catch(error){
            if(!current()||ticket!==serial)return
            body.replaceChildren()
            throw error
        }
    }
    page.refreshHome=load
    await load()
}
