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
    address.parentElement.after(el('small',tr('For contact only. This does not change your login or password recovery.')))
    const password=add(tr('Current password'))
    Object.assign(password,{type:'password',required:true,autocomplete:'current-password'})
    address.focus()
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
            const buttons=Array.from(menu.children)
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
    const choices=sharingOptions(effectiveRole()==='gm')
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

// Action icons describe familiar mechanics. Decisions that change an audience
// still name the audience and consequence in the confirmation dialog.
const actionPaths = Object.freeze({
    edit:'M14 5l5 5M4 20l4-1L21 6l-4-4L4 15z',
    delete:'M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
    refresh:'M20 10a8 8 0 1 0-1.4 7M20 4v6h-6',
    next:'M9 5l7 7-7 7',
    previous:'M15 5l-7 7 7 7',
    search:'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0M16 16l5 5',
    note:'M4 3h16v12l-6 6H4zM14 21v-6h6M8 10h7M11.5 6.5v7',
    highlight:'M6 14l10-11 5 5-10 11zM8 16l-4 4h5l1-2M3 21h18',
    bookmark:'M5 3h14v18l-7-5-7 5z'
})
function actionIcon(name,label,run,style=''){
    const b=button(null,run,('action-icon '+style).trim())
    b.title=label
    b.setAttribute('aria-label',label)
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
    return b
}
