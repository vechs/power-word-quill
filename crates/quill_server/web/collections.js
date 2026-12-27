// The current account can start a personal journal before joining a workspace.
// Never keep pages or links in browser storage or carry them between scopes.
function mountCollections(){
    $('workspace').before(button(tr('Libraries'),()=>openCollection()))
}

async function openCollection(tier='personal',focusId){
    const space=workspace, campaign=selected?.campaign_id, epoch=accountNumber
    const broad=space && space.library_access!==false && (!space.campaign_id || space.campaign_id==='00000000-0000-0000-0000-000000000000')
    const tiers={personal:tr('My knowledge')}
    if(broad)tiers.workspace=tr('Workspace')+' · '+space.name
    if(campaign)tiers.campaign=tr('Campaign')+' · '+selected.campaign
    if(!Object.hasOwn(tiers,tier))throw Error(tr('This library is unavailable.'))
    const personal=tier==='personal',leaf=tier==='campaign'
    const scope=personal?{}:leaf?{workspace:space.id,campaign}:{workspace:space.id}
    const canEdit=personal || (leaf?campaignRole(campaign):space.role)!=='viewer'
    const ticket=++generation
    const valid=()=>tab==='Collections'&&generation===ticket&&accountNumber===epoch&&
        workspace===space&&(!leaf||campaign===selected?.campaign_id)
    stopJobCheck()
    stopAudio()
    tab='Collections'
    const page=el('div',null,'notebook-screen')
    const tabs=block(page,'actions section-tabs')
    tabs.append(el('h2',tr('Knowledge')))
    for(const [key,name] of Object.entries(tiers)){
        const choose=button(name,()=>openCollection(key),key===tier?'active':'')
        choose.setAttribute('aria-pressed',String(key===tier))
        tabs.append(choose)
    }
    const back=button(selected?tr('Sessions'):tr('Settings'),()=>{
        if(!selected)return settings()
        tab='Transcript'
        renderSessions()
        return draw()
    })
    tabs.append(el('div',null,'spacer'),back)
    $('view').replaceChildren(page)
    const toolbar=block(page,'actions')
    const body=block(page,'notebook')
    const index=block(body,'')
    const detail=block(body,'note-page')
    const find=el('input')
    find.type='search'
    find.placeholder=tr('Search knowledge')
    find.setAttribute('aria-label',find.placeholder)
    const list=block(index,'note-index')
    index.prepend(find)
    let current=focusId, data, revision=0, editing
    const path='/collections'+(personal?'':'?'+new URLSearchParams(scope))

    function audience(access){
        return ({private:tr('Only me'),members:tr('Members'),gm:tr('GM only'),selected:tr('Individual members')})[access]
    }
    function description(entry){
        return [audience(entry.access),entry.inherited?tr('Inherited'):tr('Custom'),entry.clone?tr('Cloning allowed'):tr('Cloning off')].join(' · ')
    }
    function notebook(entry){
        openEntry=entry?{id:entry.id,path:materialsPath()}:null
        unreadPath=null
        tab='Materials'
        return draw()
    }
    async function save(change,next=tier){
        if(!valid())return false
        const form=$('draft').onsubmit
        const result=await request('/collections','POST',{...scope,...change})
        if(!valid()||form!==$('draft').onsubmit)return false
        if(editing)editing.saved=true
        $('popup').close()
        if(next!==tier)return openCollection(next,result.id)
        current=result.id??current
        find.value=''
        await reload()
    }
    function write(item){
        const policy_epoch=data.defaults.version
        const add=modal(item?tr('Edit'):tr('New entry'),tr('Save'),async()=>{
            if(!tools.editing())return false
            return save({action:'write',policy_epoch,id:item?.id,base:item?.version??0,title:title.value,text:text.value,category:category.value})
        })
        const title=add(tr('Title'),item?.title??'')
        const category=add(tr('Category'),item?.category??'Lore','select',
            transferCategories())
        const text=add(tr('Text'),item?.text??'','textarea')
        title.required=text.required=true
        title.maxLength=240
        const tools=noteToolbar(text,preview=>preview.append(noteProse(text.value)))
        materialEditor=editing={id:item?.id}
        watchDraft(editing,tools)
        text.parentElement.before(el('small',personal?tr('Private to your account'):description(item||data.defaults)))
        title.focus()
    }
    function permissions(item){
        const policy_epoch=data.defaults.version
        const initial=item||data.defaults
        const rootDefault=personal&&!item
        const add=modal(item?tr('Permissions'):tr('My sharing defaults'),tr('Save'),async()=>{
            const inherited=inherit.checked
            const change={policy_epoch,action:item?'permissions':'defaults',base:initial.version,id:item?.id,
                inherited,access:access.value,clone:copy.checked}
            const warning=item?tr('Change permissions for this page?'):tr('Apply these defaults to all your inheriting pages here and in every lower scope?')
            if(!await ask(warning+' '+tr('Changing a campaign audience clears its comments and reactions.')))return false
            return save(change)
        })
        const inherit=add(tr('Inherit permissions'))
        inherit.type='checkbox'
        inherit.checked=!rootDefault&&initial.inherited
        inherit.parentElement.hidden=rootDefault
        const audiences=[[tr('Only me'),'private'],[tr('Members'),'members']]
        if(item&&leaf&&['selected','gm'].includes(initial.access))
            audiences.push([audience(initial.access),initial.access])
        const access=add(tr('Readers'),initial.access,'select',audiences)
        const copy=add(tr('Allow readers to clone a text copy'))
        copy.type='checkbox'
        copy.checked=initial.clone
        const explain=el('p',rootDefault?tr('Personal pages stay private. These defaults apply to your workspaces and campaigns.'):
            item?tr('Turn off inheritance to keep this page independent.'):tr('Inherit from the closest parent with custom permissions.'),'muted')
        if(item&&['selected','gm'].includes(initial.access)){
            explain.append(' '+audience(initial.access)+'. '+tr('Use Notebook to keep a restricted audience.'))
        }
        const panel=el('div',null,'note-fields')
        $('draft').prepend(panel)
        panel.append(explain,inherit.parentElement,access.parentElement,copy.parentElement)
        inherit.onchange=()=>{
            access.disabled=copy.disabled=inherit.checked
            access.parentElement.hidden=inherit.checked||!!(item&&personal)
            copy.parentElement.hidden=inherit.checked
        }
        inherit.onchange()
    }
    async function transfer(item,clone){
        const next=clone?'personal':personal?'workspace':'campaign'
        const target=next==='workspace'?space.id:next==='campaign'?campaign:undefined
        const destination=personal?{workspace:target}:{workspace:space.id,campaign:target}
        // Preview the target audience without fetching the entire destination library.
        const defaults=clone?null:await request('/collections/defaults?'+new URLSearchParams(destination))
        const policy=defaults && {...defaults,access:defaults.visibility==='campaign'?'members':'private'}
        if(!valid()||current!==item.id)return
        const prompt=clone?tr('Create an independent text copy in My knowledge without links or attachments?'):
            tr('Promote to')+' '+tiers[next]+'? '+item.title+' · '+description(policy)
        if(!await ask(prompt)||!valid()||current!==item.id)return
        await save({action:clone?'clone':'promote',id:item.id,base:item.version,target,policy_epoch:policy?.version},next)
    }
    function show(item){
        current=item.id
        for(const b of list.children)b.setAttribute('aria-pressed',String(b.dataset.id===current))
        const card=el('article')
        detail.replaceChildren(card)
        card.append(el('p',item.category||item.kind,'kicker'),el('h1',item.title),
            el('small',description(item)),noteProse(item.text))
        const actions=block(card,'actions')
        if(leaf)actions.append(button(tr('Notebook'),()=>notebook(item)))
        if(leaf&&item.kind==='knowledge'&&typeof openCampaignKnowledge==='function')
            actions.append(button(tr('Knowledge'),()=>openCampaignKnowledge(item.id)))
        if(item.own&&canEdit){
            if(!leaf)actions.append(actionIcon('edit',tr('Edit'),()=>write(item)))
            actions.append(button(tr('Permissions'),()=>permissions(item)))
            const next=personal?'workspace':'campaign'
            if(!leaf&&tiers[next]&&(personal?space.role:campaignRole(campaign))!=='viewer')
                actions.append(button(tr('Promote to')+' '+tiers[next],()=>transfer(item,false),'primary'))
            if(item.source&&(!leaf||broad))actions.append(button(tr('Source')+' · v'+item.source.version,
                ()=>openCollection(leaf?'workspace':'personal',item.source.id)))
            if(!leaf)actions.append(actionIcon('delete',tr('Remove'),async()=>{
                if(await ask(tr('Remove')+' “'+item.title+'”? '+tr('Promoted copies will remain.'))&&valid())
                    await save({action:'delete',id:item.id,base:item.version})
            },'danger'))
        }
        if(item.clone&&(!leaf||selected.access?.copy!==false)){
            if(!personal)actions.append(button(tr('Clone to My knowledge'),()=>transfer(item,true)))
            actions.append(button(tr('Export to File'),()=>reviewCollectionExport(scope,item,
                ()=>valid()&&current===item.id&&data.pages.some(p=>p.id===item.id&&p.version===item.version&&p.clone))))
        }
    }
    function filter(){
        list.replaceChildren()
        const q=find.value.trim().toLowerCase()
        const matches=data.pages.filter(entry=>[entry.title,entry.text,entry.category,entry.kind].join(' ').toLowerCase().includes(q))
        for(const entry of matches){
            const b=button(entry.title,()=>show(entry))
            b.dataset.id=entry.id
            b.append(el('small',entry.category||entry.kind))
            list.append(b)
        }
        const selectedPage=matches.find(entry=>entry.id===current)||matches[0]
        if(selectedPage)show(selectedPage)
        else detail.replaceChildren(el('p',q?tr('No matching materials.'):tr('No pages in this library.'),'card'))
    }
    async function reload(){
        const sequence=++revision
        let result
        try{result=await request(path)}
        catch(error){
            if(!valid()||sequence!==revision)return
            $('popup').close()
            page.replaceChildren(back,button(tr('Retry'),()=>openCollection(tier)))
            throw error
        }
        if(!valid()||sequence!==revision)return
        data=result
        if(editing?.id&&editing===materialEditor&&!data.pages.some(p=>p.id===editing.id&&p.own)){
            $('popup').close()
            notice(tr('Your access to this entry changed.'))
        }
        toolbar.replaceChildren()
        if(canEdit){
            if(!leaf)toolbar.append(button(tr('New entry'),()=>write(),'primary'))
            toolbar.append(button(tr('My sharing defaults'),()=>permissions()),el('small',description(data.defaults)))
        }
        if(personal)toolbar.append(button(tr('Import documents'),()=>reviewCollectionImport(valid,save,data.defaults.version)))
        if(leaf)toolbar.append(button(tr('Notebook'),()=>notebook()))
        toolbar.append(actionIcon('refresh',tr('Refresh'),reload))
        if(focusId&&!data.pages.some(entry=>entry.id===focusId))notice(tr('The source is unavailable.'))
        focusId=undefined
        filter()
    }
    find.oninput=()=>{if(data)filter()}
    page.refreshCollection=reload
    await reload()
}
