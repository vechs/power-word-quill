import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(condition,message)=>{if(!condition)throw Error(message)}
    const form=$('draft')
    const buttonNamed=label=>{
        const action=[...form.querySelectorAll('button')].find(b=>b.textContent===label)
        check(action&&!action.disabled,'Missing action '+label)
        return action
    }
    {
    // An invitation to take ownership can arrive even with no workspace.
    const offer={id:uid(),name:'<Synthetic>',direction:'incoming',workspace_id:uid(),workspace_name:'Coast'}
    const other={id:uid(),name:'Other',role:'owner'}
    const denied={id:uid(),name:'Unrelated',role:'viewer'}
    offer.allowed_workspaces=[other.id,denied.id]
    const requests=[]
    let options=[]
    const originalRequest=request,originalStart=start
    start=async id=>requests.push(id)
    request=async(path,method,body)=>{
        if(path==='/workspaces')return options
        if(path==='/campaign-transfers')return [offer]
        check(path==='/campaign-transfers/'+offer.id&&method==='POST','Incorrect transfer')
        requests.push(body)
        return {id:other.id}
    }
    await campaignTransfers()
    await buttonNamed('Review transfer').onclick()
    check(form.querySelector('select').value==='new','Must allow creation without a destination')
    form.querySelector('input').value='  New coast '
    await form.onsubmit({preventDefault(){}})
    check(requests[0]?.name==='New coast'&&requests[1]===other.id,'Transfer to new workspace')
    options=[other,denied,{id:offer.workspace_id,name:'Source',role:'owner'}]
    await campaignTransfers()
    await buttonNamed('Review transfer').onclick()
    const choices=form.querySelector('select')
    check(choices.options.length===3&&choices.options[1].value===other.id,'Filter transfer choices')
    choices.value=other.id
    choices.onchange()
    await form.onsubmit({preventDefault(){}})
    check(requests[2].workspace_id===other.id,'Transfer to existing workspace')
    await campaignTransfers()
    await buttonNamed('Review transfer').onclick()
    await buttonNamed('Decline transfer').onclick()
    check(requests[4]?.action==='decline','Decline transfer')
    offer.direction='outgoing'
    await campaignTransfers()
    await buttonNamed('Review transfer').onclick()
    await form.onsubmit({preventDefault(){}})
    check(requests[6]?.action==='cancel','Cancel transfer')
    workspace={id:uid(),role:'owner',name:'Coast',campaign_roles:{delegated:'viewer'}}
    const recipient={user_id:uid(),name:'River',role:'player'}
    let payload
    request=async(path,method,body)=>{
        if(path==='/workspaces')return [workspace,other,denied]
        if(path===root()+'/campaigns')return [{id:'port',name:'Port'},{id:'harbour',name:'Harbour'},{id:'delegated',name:'Other'}]
        check(path===root()+'/members/'+recipient.user_id&&method==='PATCH','Owner handoff endpoint')
        payload=body
    }
    await transferWorkspace(workspace,recipient)
    const keep=form.querySelectorAll('input[type=checkbox]')
    check(keep.length===2&&!keep[0].checked&&!keep[1].checked,'Default all owned campaigns to transfer')
    keep[0].click()
    const destination=form.querySelector('select')
    check(destination.options.length===3&&destination.options[1].value===other.id,'Only other owned workspaces')
    destination.value=other.id
    destination.onchange()
    const confirm=[...form.querySelectorAll('input')].at(-1)
    confirm.value='TRANSFER'
    await form.onsubmit({preventDefault(){}})
    check(payload.role==='owner'&&payload.campaigns.join(',')==='port,harbour','Reviewed ownership snapshot')
    check(payload.workspace_id===other.id&&payload.keep.join(',')==='port','Retained campaigns and destination')
    start=originalStart
    request=originalRequest
    }
    const sample={id:uid(),role:'viewer',hold_sessions:true,expires:'2030-01-01T00:00:00Z'}
    workspace={id:uid(),role:'owner'}
    const campaign={id:uid(),name:'Port'}
    let permit=false, revoked=0
    answerDialogs(()=>permit)
    const base=root()+'/invitations'
    const scope='?campaign_id='+campaign.id
    request=async(path,method)=>{
        if(method==='DELETE'){
            check(path===base+'/'+sample.id+scope,'Incorrect revoke target')
            revoked++
            return
        }
        check(path===base+scope,'Incorrect listing scope')
        return [sample]
    }
    await pendingInvitations(workspace,campaign)
    check(form.textContent.includes(sample.id.slice(0,8))&&form.textContent.includes('Notebook only'),'Missing invitation details')
    await buttonNamed('Revoke').onclick()
    check(!revoked,'Dismissal revoked invitation')
    permit=true
    await buttonNamed('Revoke').onclick()
    check(revoked===1&&form.textContent.includes('Revoked'),'Revocation failed')
    let finish
    request=()=>new Promise(resolve=>finish=resolve)
    const stale=pendingInvitations(workspace,campaign)
    modal('Another view','Done',()=>{})
    finish([sample])
    await stale
    check(!form.textContent.includes(sample.id.slice(0,8)),'Stale invitation listing')
    const activity={at:sample.expires,action:'Approved QR sign-in'}
    request=async path=>{
        check(path==='/account/activity','Incorrect history endpoint')
        return [activity]
    }
    await accountActivity()
    check(form.textContent.includes(activity.action),'Missing account activity')
    request=()=>new Promise(resolve=>finish=resolve)
    const changing=accountActivity()
    accountNumber++
    finish([activity])
    await changing
    check(!form.textContent.includes(activity.action),'Previous account activity displayed')
    // A reference is only a lookup hint. Test a collision, a hostile display
    // name, duplicated labels and a stale confirmation against a new account.
    $('popup').close()
    const list=el('div')
    document.body.append(list)
    const stamp='2029-01-01T00:00:00Z'
    const phone={id:'b1234567'+uid().slice(8),kind:'device',label:'Tablet',created:stamp,expires:sample.expires}
    const qr={...phone,id:'a1234567'+uid().slice(8),kind:'qr',approved_by:phone.id,label:'<img src="unknown">'}
    const browser={...phone,id:'a1234567'+uid().slice(8),kind:'browser',current:true}
    tab='Settings'
    deviceList(list,[phone,qr,browser],generation)
    const filter=value=>{
        const search=list.querySelector('input')
        search.value=value
        search.oninput()
        return [...list.querySelectorAll('.card:not([hidden])')]
    }
    const search=list.querySelector('input')
    check(search.type==='search' && search.getAttribute('aria-label'),'Missing device filter label')
    check(!list.querySelector('img'),'Device name rendered as markup')
    check(filter(' tABlet ').length===2 && filter(' #A1234567 ').length===2,'Device name or reference collision')
    check(filter('a1234567').length===2,'Reference without hash')
    check(filter('#missing').length===0 && list.querySelector('[role=status]').textContent===tr('No matching devices.'),'No matches')
    const [parent,child,here]=filter('')
    check(!here.querySelector('button') && child.textContent.includes('#'+phone.id.slice(0,8)),'Current or delegated device')
    let deleted
    request=async(path,method)=>{check(method==='DELETE','Unexpected device action');deleted=path}
    await parent.querySelector('button').onclick()
    check(!deleted && form.textContent.includes('QR') && form.textContent.includes('#'+phone.id.slice(0,8)),'Missing parent confirmation')
    $('popup').close()
    await child.querySelector('button').onclick()
    accountNumber++
    await form.onsubmit({preventDefault(){}})
    check(!deleted && $('problem').textContent===tr('Your session changed.'),'Stale confirmation')
    $('popup').close()
    list.replaceChildren()
    deviceList(list,[phone,qr,browser],generation)
    const restore=settings
    let refreshed=0
    settings=async()=>{refreshed++}
    await filter('#a1234567')[0].querySelector('button').onclick()
    check(!deleted && form.textContent.includes(qr.label),'Child confirmation')
    await form.onsubmit({preventDefault(){}})
    check(deleted==='/devices/'+qr.id && refreshed===1,'Revocation must use the selected full ID')
    settings=restore
    list.remove()
    history.replaceState(null,'','#account')
    const space={id:uid(),username:'reader',role:'reader'}
    let opened=0, drawn=0, sessions=[{campaign_id:uid(),id:uid(),name:'Notes',campaign:'Coast'}]
    // Exercise real workspace switching and the initial refresh. Neither
    // transcript data nor a media preview should be requested on this route.
    connect=()=>{}
    draw=async()=>{drawn++}
    request=async path=>{
        if(path==='/workspaces')return [space]
        check(path===root()+'/catalog?view=true','Unexpected account navigation')
        return {sessions}
    }
    settings=async()=>{opened++}
    await start()
    check(opened===1 && !drawn && tab==='Settings','Account link opened a transcript')
    await refresh()
    check(opened===1,'Repeated refresh replaced unchanged account settings')
    sessions=[]
    await start()
    check(opened===2 && !drawn && tab==='Settings','Empty workspace hid account settings')
    history.replaceState(null,'','#account-extra')
    await start()
    check(opened===2 && tab==='Home','Unexpected fragment opened settings')
    // An independent signup has an account, but no workspace yet.
    settings=restore
    request=async path=>{
        if(path==='/workspaces'||path==='/devices')return []
        if(path==='/account/settings')return {username:'mariner'}
        if(path==='/oauth/providers')return {enabled:[],linked:[]}
        throw Error('Unexpected workspace request after signup')
    }
    await start()
    check(!workspace && $('workspace').hidden && tab==='Settings','Fresh account entered a workspace')
    const choices=[...$('view').querySelectorAll('button')].map(b=>b.textContent)
    check(choices.includes('Create workspace')&&choices.includes('Join workspace'),'Missing onboarding options')
    // Start a personal page without a workspace. Check one-way promotion,
    // local overrides and revocation using synthetic account values.
    const action=label=>{
        const control=[...$('view').querySelectorAll('button')].find(b=>b.textContent===label)
        check(control&&!control.disabled,'Missing action '+label)
        return control.onclick()
    }
    const personal=uid(), parentID=uid(), leaf=uid(), wid=uid(), cid=uid()
    const pages=[]
    const defaults={access:'private',clone:false,inherited:false,version:1}
    let write
    request=async(path,method,body)=>{
        if(method==='POST'){
            write=body
            if(body.action==='write'){
                pages.push({id:personal,...body,own:true,version:1,access:'private',inherited:true})
                return {id:personal,version:1}
            }
            return {id:leaf,version:2}
        }
        if(path==='/collections/defaults?workspace='+wid+'&campaign='+cid)
            return {visibility:'private',clone:false,version:1,inherited:false}
        if(path==='/collections')return {defaults,pages}
        if(path==='/collections?workspace='+wid)return {defaults,pages:[{...pages[0],id:parentID,source:{id:personal,version:1}}]}
        check(path==='/collections?workspace='+wid+'&campaign='+cid,'Unexpected scope')
        return {defaults,pages:[{...pages[0],id:leaf,clone:true,source:{id:parentID,version:1}}]}
    }
    const knowledge=[...$('account').querySelectorAll('button')].find(b=>b.textContent==='Libraries')
    check(knowledge,'Knowledge missing from account')
    await knowledge.onclick()
    await action(tr('New entry'))
    form.querySelector('input').value='<img src=x>'
    form.querySelector('textarea').value='**Secret**'
    const dismissed=new Promise(resolve=>$('popup').addEventListener('close',resolve,{once:true}))
    await form.onsubmit({preventDefault(){}})
    await dismissed
    check(write.policy_epoch===1&&write.action==='write'&&!write.workspace&&!$('view').querySelector('img'),'Personal write or HTML injection')
    workspace={id:wid,name:'Fleet',role:'owner'}
    selected={id:uid(),campaign_id:cid,campaign:'Voyage'}
    catalog={sessions:[selected]}
    await openCollection('workspace')
    permit=true
    const promotion=getComputedStyle($('view').querySelector('.note-page .actions button.primary'))
    check(promotion.color!==promotion.backgroundColor,'Unreadable promotion label')
    await action('Promote to Campaign · Voyage')
    check(write.policy_epoch===1&&write.action==='promote'&&write.id===parentID&&write.workspace===wid&&write.target===cid,'Promotion target')
    await action('Permissions')
    const [inherit,clone]=form.querySelectorAll('input[type=checkbox]')
    check(inherit.checked&&clone.disabled,'Inheriting pages must not edit permission flags')
    inherit.checked=false
    inherit.onchange()
    clone.checked=false
    const closed=new Promise(resolve=>$('popup').addEventListener('close',resolve,{once:true}))
    await form.onsubmit({preventDefault(){}})
    await closed
    check(write.policy_epoch===1&&write.action==='permissions'&&write.campaign===cid&&!write.inherited&&!write.clone,'Wrong override')
    await action('Clone to My knowledge')
    check(write.action==='clone'&&write.id===leaf&&!write.target,'Cloning copied into the wrong scope')
    workspace.campaign_id=cid
    await openCollection()
    check(!$('view').textContent.includes('Fleet'),'Campaign grant revealed workspace library')
    let deliver
    request=()=>new Promise(resolve=>{deliver=resolve})
    const pending=openCollection('campaign')
    accountNumber++
    deliver({defaults,pages:[{...pages[0],title:'Hidden title'}]})
    await pending
    check(!$('view').textContent.includes('Hidden title'),'Stale account rendered page')
    // Markdown and JSON are inert until explicit review. Incoming metadata
    // cannot supply an audience, HTML or a document identity.
    const expected={title:'Vault note',text:'<img src=x> [[Harbour]]',category:'Location'}
    for(const format of ['json','obsidian']){
        const file=new File([transferDocument(expected,format)],format==='json'?'entry.json':'entry.md')
        const loaded=await readTransfer(file)
        check(Object.keys(expected).every(key=>loaded[key]===expected[key]),'Round trip '+format)
    }
    let submitted
    reviewCollectionImport(()=>true,change=>{submitted=change},42)
    const input=form.querySelector('input[type=file]')
    const files=new DataTransfer()
    files.items.add(new File([JSON.stringify({...expected,id:uid(),clone:true,access:'members'})],'entry.json'))
    input.files=files.files
    await input.onchange()
    check(!submitted&&!form.querySelector('img')&&form.querySelector('textarea').value===expected.text,'Premature import')
    form.querySelector('textarea').value='Edited'
    await form.onsubmit({preventDefault(){}})
    check(submitted.text==='Edited'&&submitted.policy_epoch===42&&!submitted.id&&!submitted.clone&&!submitted.access,'Permission injection')
    let downloads=0,reads=0
    const click=HTMLAnchorElement.prototype.click
    HTMLAnchorElement.prototype.click=()=>downloads++
    request=async(path,method,body)=>{
        check(path==='/collections'&&method==='POST'&&body.action==='export'&&body.base===7,'Wrong transfer payload')
        reads++
        return expected
    }
    await reviewCollectionExport({workspace:wid},{id:leaf,title:'Vault note',version:7},()=>true)
    check(!downloads&&reads===1&&form.querySelector('textarea').readOnly,'Missing review')
    await form.onsubmit({preventDefault(){}})
    check(downloads===1&&reads===2,'Missing revalidation')
    HTMLAnchorElement.prototype.click=click
    // Discard delayed search rows when the account changes.
    const shelf=el('div')
    document.body.append(shelf)
    selected={id:cid+'/'+leaf,campaign_id:cid,name:'Session'}
    catalog={sessions:[selected]}
    campaignSearch(shelf)
    shelf.querySelector('details').open=true
    shelf.querySelector('input').value='token'
    let respond
    request=async path=>path.endsWith('/searches')?[]:new Promise(resolve=>{respond=resolve})
    const run=shelf.querySelector('button').onclick()
    await Promise.resolve()
    accountNumber++
    respond({rows:[{line:uid(),session:leaf,text:'Protected'}]})
    await run
    check(!shelf.textContent.includes('Protected'),'Expired search result')
}

await checkBrowser('Accounts',probe)
