// The bundle contains only PWQ artwork. Never parse account or document data as SVG.
function appIcon(index){
    const icon=new DOMParser().parseFromString(pwqIcons[index],'image/svg+xml').documentElement
    icon.setAttribute('aria-hidden','true')
    icon.setAttribute('width','24')
    icon.setAttribute('height','24')
    return document.importNode(icon,true)
}

function sharingOptions(gm){
    const options=[[tr('Only me'),'private'],[tr('Individual members'),'selected'],[tr('Campaign members'),'campaign']]
    if(gm)options.push([tr('GM only'),'gm'])
    return options
}
function avatarLabel(name){
    const avatar=$('manage')
    avatar.textContent=initials(name)
    avatar.title=name+' · '+tr('Account settings')
    avatar.setAttribute('aria-label',avatar.title)
}
async function accountForm(page){
    const epoch=accountNumber
    const profile=await request('/account/settings')
    if(epoch!==accountNumber || $('popup').open)return
    const identity=page==='profile'
    const add=modal(identity?tr('Profile'):tr('Preferences'),tr('Save'),async()=>{
        const display_name=identity?field.value.trim():profile.display_name
        const default_visibility=identity?profile.default_visibility:field.value
        await request('/account/settings','PUT',{display_name,default_visibility,base:profile.version})
        if(epoch!==accountNumber)return false
        avatarLabel(display_name||profile.username)
        if(workspace)Object.assign(workspace,{display_name,default_visibility})
    })
    const field=identity?add(tr('Display name'),profile.display_name):
        add(tr('Default sharing'),profile.default_visibility,'select',sharingOptions(true))
    if(identity){
        field.maxLength=120
        field.placeholder=profile.username
        field.parentElement.before(el('small','@'+profile.username))
    }else{
        field.parentElement.after(el('small',tr('GM only falls back to Only me outside your GM campaigns.')))
    }
    field.focus()
}
async function changeEmail(){
    const epoch=accountNumber
    const {email}=await request('/account/email')
    if(epoch!==accountNumber || $('popup').open)return
    const add=modal(tr('Contact email'),tr('Save'),async()=>{
        try{await request('/account/email','POST',{current:password.value,email:address.value.trim()})}
        finally{password.value=''}
    })
    const address=add(tr('Contact email'),email||'')
    address.type='email'
    address.autocomplete='email'
    address.maxLength=254
    address.parentElement.after(el('small',tr('Saving clears email verification. Verify the address again in the main browser app.')))
    const password=add(tr('Current password'))
    Object.assign(password,{type:'password',required:true,autocomplete:'current-password'})
    address.focus()
}
async function showLicenses(){
    const epoch=accountNumber
    const add=modal(tr('Licenses'),tr('Close'),()=>{})
    const search=add(tr('Search by project or license'))
    search.type='search'
    const list=el('section',tr('Loading…'),'licenses')
    search.parentElement.after(list)
    search.focus()
    try{
        let entries
        if(demo)entries=pwqDemoLicenses
        else{
            const response=await fetch(serverBase()+'/licenses.json',{mode:'same-origin',redirect:'error',credentials:'omit'})
            if(!response.ok)throw Error()
            entries=await response.json()
        }
        if(epoch!==accountNumber || !list.isConnected || !$('popup').open)return
        function filter(){
            const query=search.value.trim().toLowerCase()
            list.replaceChildren()
            for(const {name,license,role,text} of entries){
                if(![name,license,role].some(s=>s.toLowerCase().includes(query)))continue
                const row=el('details')
                row.append(el('summary',license?name+' · '+license:name))
                if(role)row.append(el('strong',role))
                row.append(el('p',text||tr('This package did not include a license file.'),'preserve'))
                list.append(row)
            }
            if(!list.childElementCount)list.textContent=tr('No matching licenses.')
        }
        search.oninput=filter
        filter()
    }catch{
        list.textContent=tr('Could not load licenses. Reopen to try again.')
    }
}
function accountMenu(){
    const trigger=$('manage'),menu=$('account-menu'),logout=$('logout')
    trigger.setAttribute('aria-controls',menu.id)
    function toggle(open){
        menu.hidden=!open
        trigger.setAttribute('aria-expanded',String(open))
        if(open)menu.firstElementChild.focus()
    }
    function action(title,run){
        const b=button(title,()=>{toggle(false);trigger.focus();return run()})
        logout.before(b)
    }
    action(tr('Profile'),()=>accountForm('profile'))
    action(tr('Preferences'),()=>accountForm('preferences'))
    action(tr('Security'),()=>{
        if(!demo)return settings()
        modal(tr('Security'),tr('Close'),()=>{})
        $('draft').prepend(el('p',tr('Security settings are unavailable in the demo.')))
    })
    if(!demo){
        action(tr('Campaign transfers'),campaignTransfers)
        logout.previousElementSibling.id='campaign-transfers'
    }
    action(tr('Licenses'),showLicenses)
    const end=logout.onclick
    logout.onclick=async()=>{
        toggle(false)
        trigger.focus()
        if(await ask(tr('Sign out of PWQ Server?')))await end()
    }
    toggle(false)
    trigger.onclick=()=>toggle(menu.hidden)
    trigger.onkeydown=e=>{if(e.key==='ArrowDown'){e.preventDefault();toggle(true)}}
    menu.onkeydown=e=>{
        if(e.key==='Escape'){e.preventDefault();toggle(false);trigger.focus()}
        if(['ArrowUp','ArrowDown'].includes(e.key)){
            e.preventDefault()
            const buttons=Array.from(menu.children).filter(b=>!b.hidden)
            const i=buttons.indexOf(document.activeElement)
            buttons[(i+(e.key==='ArrowDown'?1:-1)+buttons.length)%buttons.length].focus()
        }
    }
    const outside=e=>{if(!menu.contains(e.target) && !trigger.contains(e.target))toggle(false)}
    document.addEventListener('pointerdown',outside)
    document.addEventListener('focusin',outside)
}

// A home note is stored in this browser profile, separate from all server audiences.
// Scope keys by authenticated user as well as workspace and campaign.
function localScope(){
    return JSON.stringify([workspace.user_id,workspace.id,selected.campaign_id])
}
async function privateNotes(scope,change){
    if(demo)return demo.localNotes(change)
    const db=await new Promise((resolve,reject)=>{
        const open=indexedDB.open('pwq-private-notes',1)
        open.onupgradeneeded=()=>open.result.createObjectStore('notes').createIndex('scope','scope')
        open.onsuccess=()=>resolve(open.result)
        open.onerror=()=>reject(open.error)
    })
    try {
        return await new Promise((resolve,reject)=>{
            const tx=db.transaction('notes',change?'readwrite':'readonly')
            const store=tx.objectStore('notes')
            const key=change && [scope,change.id]
            const read=change?store.get(key):store.index('scope').getAll(scope)
            let result
            read.onsuccess=()=>{
                if(!change){result=read.result.map(row=>row.item);return}
                if((read.result?.item.version||0)!==change.base){tx.abort();return}
                if(change.item)store.put({scope,item:change.item},key)
                else store.delete(key)
            }
            tx.oncomplete=()=>resolve(result)
            tx.onabort=()=>reject(tx.error||Error(tr('Reopen this entry before saving.')))
        })
    }finally{db.close()}
}

function noteDestination(item,visibility,people,canStore){
    const choices=sharingOptions(effectiveRole()==='owner')
    const label=visibility.parentElement
    const group=el('div',null,'note-destination')
    const toggle=button('',()=>{
        if(!item && canStore){
            group.home=!group.home
            render()
            $('draft').dispatchEvent(new Event('input'))
        }
    })
    group.home=!!item?.local
    group.append(toggle,label)
    $('draft').prepend(group,people)
    toggle.disabled=!!item || !canStore
    function render(){
        toggle.replaceChildren(appIcon(group.home?1:2))
        toggle.title=group.home?tr('Private on this device'):tr('PWQ Server')
        toggle.setAttribute('aria-label',toggle.title)
        toggle.setAttribute('aria-pressed',String(!group.home))
        label.hidden=group.home
        people.hidden=group.home||visibility.value!=='selected'
    }
    visibility.setAttribute('aria-label',tr('Who can read this?'))
    label.firstChild.remove()
    visibility.onchange=render
    if(!choices.some(([,id])=>id===visibility.value))visibility.value='private'
    render()
    return group
}

// The account can have pending offers even after its last membership ended.
function transferCount(offers) {
    const count=offers.filter(o=>o.direction==='incoming').length
    $('campaign-transfers').textContent=tr('Campaign transfers')+(count?' · '+count:'')
    $('manage').classList.toggle('transfers-pending',count>0)
}
async function refreshTransferCount(){
    const current=accountNumber
    const restricted=Boolean(sessionStorage.getItem('pwq.qr'+serverBase()))
    $('campaign-transfers').hidden=restricted
    transferCount([])
    if(restricted)return
    try{
        const offers=await request('/campaign-transfers')
        if(current===accountNumber&&!$('popup').open)transferCount(offers)
    }catch{/* A transfer badge must never block sign-in. */}
}
async function campaignTransfers(){
    if(demo || sessionStorage.getItem('pwq.qr'+serverBase()))return
    const epoch=accountNumber
    modal(tr('Campaign transfers'),tr('Close'),()=>{})
    const list=el('section',tr('Loading…'))
    $('draft').prepend(list)
    const current=()=>epoch===accountNumber && $('popup').open && $('draft').contains(list)
    try{
        const [offers,spaces]=await Promise.all([request('/campaign-transfers'),request('/workspaces')])
        if(!current())return
        transferCount(offers)
        list.replaceChildren()
        if(!offers.length)list.append(el('p',tr('No pending campaign transfers.')))
        for(const [key,label] of [['incoming',tr('Received')],['outgoing',tr('Sent')]]){
            const rows=offers.filter(o=>o.direction===key)
            if(!rows.length)continue
            list.append(el('h3',label))
            for(const offer of rows){
                const card=el('article')
                card.append(el('strong',offer.name),el('p',offer.workspace_name,'muted'),
                    button(tr('Review transfer'),()=>{if(current())reviewTransfer(offer,spaces)}))
                list.append(card)
            }
        }
    }catch(error){
        if(current()){list.replaceChildren();report(error)}
    }
}
function transferDestination(add,submit,spaces,source,allowedIds){
    const allowed=spaces.filter(w=>w.role==='owner' && w.id!==source &&
        (!allowedIds||allowedIds.includes(w.id)))
    const choice=add(tr('Destination'),allowed.length?'':'new','select',[
        [tr('Choose a workspace'),''],...allowed.map(w=>[w.name,w.id]),[tr('Create a new workspace'),'new']
    ])
    const name=add(tr('Workspace name'))
    name.autocomplete='off'
    function show(active){
        choice.parentElement.hidden=!active
        name.parentElement.hidden=!active||choice.value!=='new'
        submit.disabled=active&&!choice.value
    }
    choice.onchange=()=>show(true)
    show(true)
    return {show,read(){
        if(choice.value==='new'){
            const value=name.value.trim()
            if(!value||new TextEncoder().encode(value).length>160)throw Error(tr('Enter a valid workspace name.'))
            return {name:value}
        }
        if(!allowed.some(w=>w.id===choice.value))throw Error(tr('Choose a workspace'))
        return {workspace_id:choice.value}
    }}
}
function reviewTransfer(offer,spaces){
    const incoming=offer.direction==='incoming',epoch=accountNumber
    let destination,decline,busy=false
    const add=modal(tr('Campaign transfers'),incoming?tr('Accept transfer'):tr('Cancel transfer'),async()=>{
        if(!incoming)return save({action:'cancel'})
        return save({action:'accept',...destination.read()})
    })
    const submit=$('draft').querySelector('button.primary')
    submit.before(el('h3',offer.name),el('p',offer.workspace_name,'muted'))
    async function save(body){
        const current=()=>epoch===accountNumber && $('popup').open && $('draft').contains(submit)
        if(busy || !current())return false
        busy=submit.disabled=true
        if(decline)decline.disabled=true
        try{
            const result=await request('/campaign-transfers/'+encodeURIComponent(offer.id),'POST',body)
            if(epoch===accountNumber){
                if(current())$('popup').close()
                await start(result?.id||workspace?.id)
            }
        }catch(error){
            if(current()){
                await campaignTransfers()
                if(epoch===accountNumber)report(error)
            }
        }
        return false
    }
    if(!incoming){
        submit.before(el('p',tr('Campaign access is paused until the recipient responds. Cancelling returns it to the original workspace.')))
        return
    }
    submit.before(el('p',tr('You will own the campaign. Acceptance clears previous access, job history and integrations. Workspace members do not automatically gain access. Invite players again and reconnect integrations. Declining returns the campaign to the sender.')))
    destination=transferDestination(add,submit,spaces,offer.workspace_id,offer.allowed_workspaces??[])
    decline=button(tr('Decline transfer'),()=>save({action:'decline'}))
    submit.after(decline)
}

async function transferWorkspace(space,member){
    const epoch=accountNumber
    const root='/workspaces/'+space.id
    let destination,confirmation,saving=false
    const boxes=[]
    const add=modal(tr('Transfer workspace ownership'),tr('Transfer workspace'),async()=>{
        if(saving||!current()||!confirmation)return false
        if(confirmation.value!=='TRANSFER')throw Error('Type TRANSFER to confirm.')
        const keep=boxes.filter(c=>c.box.checked).map(c=>c.id)
        const body={role:'owner',expected_role:member.role,campaign_id:null,confirmation:'TRANSFER',
            campaigns:boxes.map(c=>c.id),...(keep.length?{keep,...destination.read()}:{})}
        saving=true
        try{
            await request(root+'/members/'+member.user_id,'PATCH',body)
            if(workspace===space&&epoch===accountNumber)await start(space.id)
        }finally{saving=false}
    })
    const submit=$('draft').querySelector('button.primary')
    const current=()=>epoch===accountNumber&&workspace===space&&$('popup').open&&submit.isConnected
    submit.disabled=true
    const title=el('strong',space.name+' → '+member.name)
    submit.before(title,el('p',tr('The new owner becomes GM of every campaign left in this workspace. You become an editor. Unused invitations expire.')))
    const [campaigns,spaces]=await Promise.all([request(root+'/campaigns'),request('/workspaces')])
    if(!current())return
    const owned=campaigns.filter(c=>ownsCampaign(c.id))
    submit.disabled=false
    if(owned.length){
        const list=el('div',null,'transfer-campaigns')
        list.append(el('strong',tr('Campaigns to keep')))
        for(const campaign of owned){
            const box=el('input'),label=el('label')
            box.type='checkbox'
            label.append(box,el('span',campaign.name))
            list.append(label)
            boxes.push({id:campaign.id,box})
        }
        const warning=el('p',tr('Selected campaigns move first. They lose previous access grants, job history, public links and integrations. Invite players again.'))
        submit.before(list,warning)
        destination=transferDestination(add,submit,spaces,space.id)
        list.onchange=()=>{
            warning.hidden=!boxes.some(c=>c.box.checked)
            destination.show(!warning.hidden)
        }
        list.onchange()
    }
    confirmation=add(tr('Type TRANSFER to confirm'))
    confirmation.required=true
}
