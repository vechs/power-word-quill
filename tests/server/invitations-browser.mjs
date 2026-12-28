// Exercise PWQ's login and invitation controls against synthetic responses.
import {checkBrowser} from './browser.mjs'
async function probe(){
    const check=(value,msg)=>{if(!value)throw Error(msg+' '+$('problem').textContent+' '+$('notice').textContent)}
    const code='a'.repeat(64),invite=location.origin+'/#invite='+code
    const popup=$('popup'),form=$('draft'),login=$('login')
    const until=async predicate=>{
        for(let i=0;i<150;i++){
            if(predicate())return
            await new Promise(r=>setTimeout(r,30))
        }
        check(false,'Missing invitation')
    }
    const submit=()=>form.onsubmit({preventDefault(){}})
    let joined=0,declined=0,expired=false
    const space={id:uid(),username:'crew',user_id:uid(),role:'player',name:'Coast'}
    const data={workspace:space.name,campaign_id:uid(),campaign:'Tide <img>',hold_sessions:true,
        username:space.username,role:'player',expires:new Date().toISOString()}
    request=async(url,method,body)=>{
        if(url==='/register'||url==='/login'){
            check(url==='/register'?body.defer_join&&body.invitation===code:!('invitation' in body),'Password request scope')
            return {token:'signed'}
        }
        if(url==='/browser/qr'){
            check(body.challenge.length===43,'Missing verifier proof')
            return {id:uid(),pixels:'1001',width:2}
        }
        if(url==='/browser/exchange'){
            if(body.method==='oauth')check(body.code==='b'.repeat(64)&&body.verifier==='proof','Lost provider state')
            else check(body.method==='qr'&&body.verifier.length===43,'Missing QR verifier')
            return {token:'signed'}
        }
        if(url==='/workspaces')return joined?[space]:[]
        if(url==='/account/settings')return space
        if(url.startsWith('/join')){
            check(token()==='signed'&&body.invitation===code&&method==='POST','Invitation before authentication')
            if(expired)throw Object.assign(Error(),{status:404})
            if(url==='/join/preview')return data
            if(url==='/join/decline'){declined++;return}
            joined++
            return {id:space.id,campaign:null}
        }
        throw Error('Unexpected route '+url)
    }
    switchTo=async space=>{workspace=space;accountNumber++}
    const paste=()=>{
        history.replaceState(null,'','/#invite='+code)
        window.dispatchEvent(new HashChangeEvent('hashchange'))
        check(!location.hash && pendingLink()===code,'Fragment not scrubbed or saved')
    }
    const review=async()=>{
        await until(()=>popup.open&&$('heading').textContent===tr('Campaign invitation'))
        check(form.textContent.includes(data.campaign)&&!form.querySelector('img')&&
            form.textContent.includes(tr('Notebook only until configured')),'Wrong invitation details')
    }
    shareInvitation({id:uid(),invitation:code})
    check(form.querySelector('input').value===invite,'Not a pasteable invitation link')
    popup.close()
    for(const method of ['register','login','oauth','qr']){
        reset()
        paste()
        check(!$('invite-hint').hidden&&$('registration-policy').parentElement.hidden,'Code should already be supplied')
        if(method==='oauth'){
            sessionStorage.setItem(oauthKey,'proof')
            history.replaceState(null,'','/#signin='+'b'.repeat(64))
            await mountInvitations()
            check(!location.hash && !sessionStorage.getItem(oauthKey),'Provider grant retained')
        }else if(method==='qr'){
            await scanSignIn()
            check(sessionStorage.getItem('pwq.qr')==='1','Missing QR session')
        }else{
            login.elements.username.value='crew'
            login.elements.password.value='test-only-credential'
            await login.onsubmit({preventDefault(){},target:login,submitter:{value:method}})
        }
        await review()
        check(!joined,'Joined without approval')
        await form.querySelector('button[type=button]').onclick()
        check(!pendingLink()&&!popup.open&&!joined,'Decline kept the invitation')
    }
    check(declined===4,'Missing decline')
    paste()
    await review()
    popup.close()
    await $('review-invite').onclick()
    await review()
    await submit()
    check(joined===1 && workspace.id===space.id && !pendingLink(),'Failed to open accepted workspace')
    // A fresh tab gets a private channel for the link decision only.
    if(globalThis.SharedWorker){
        const second=new SharedWorker('/invitation-tabs.js').port
        const {port1,port2}=new MessageChannel()
        const waiting=new Promise(resolve=>{port1.onmessage=e=>resolve(e.ports[0])})
        second.postMessage('find',[port2])
        const peer=await waiting
        check(peer,'No signed-in peer')
        const preview=await peerRequest(peer,'preview',code)
        check(preview.workspace===space.name&&!preview.token,'Unexpected cross-tab credentials')
        await peerRequest(peer,'decline',code)
        check(declined===5,'Missing cross-tab response')
        second.close()
    }
    expired=true
    paste()
    await until(()=>!pendingLink())
    check(!popup.open&&$('notice').textContent===tr('This invitation has expired or is unavailable.'),'Expired invitation')
}
await checkBrowser('Invitation sign-in and decisions',probe)
