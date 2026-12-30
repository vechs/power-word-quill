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
