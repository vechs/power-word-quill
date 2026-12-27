import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(condition,message)=>{if(!condition)throw Error(message)}
    const form=$('draft')
    const buttonNamed=label=>{
        const action=[...form.querySelectorAll('button')].find(b=>b.textContent===label)
        check(action&&!action.disabled,'Missing action '+label)
        return action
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
    check(opened===2 && tab==='Transcript','Unexpected fragment opened settings')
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
}

await checkBrowser('Accounts',probe)
