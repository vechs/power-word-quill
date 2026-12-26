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
    window.confirm=()=>permit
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
    history.replaceState(null,'','#account')
    const space={id:uid(),username:'reader'}
    request=async path=>{check(path==='/workspaces','Unexpected account navigation');return [space]}
    switchTo=async current=>{workspace=current}
    let opened=0
    settings=async()=>{opened++}
    await start()
    check(opened===1,'Did not open account settings')
    history.replaceState(null,'','#account-extra')
    await start()
    check(opened===1,'Unexpected fragment opened settings')
}

await checkBrowser('Accounts',probe)
