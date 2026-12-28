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
    check(!login.elements.invitation, 'Registration must use a link')
    registrationPolicy({require_invitation:false})
    check(!$('signup').hidden,'Open registration missing')
    registrationPolicy({require_invitation:true})
    check($('signup').hidden,'Sign up shown without a required invitation')
    showProviders(['discord','google','facebook','google','oidc','unknown'])
    const choices=[...$('providers').querySelectorAll('button')]
    check(choices.map(b=>b.className).join(',')==='login-google,login-discord,login-facebook,login-oidc,login-qr','Unexpected provider buttons')
    check(choices.every(b=>b.type==='button' && b.querySelector('img').getAttribute('src')==='/'+b.className+'.svg'),'Non-local provider icon or credential submit')
    await Promise.all(choices.map(b=>b.querySelector('img').decode()))
    check(choices.every(b=>b.clientWidth===login.querySelector('button[value=login]').clientWidth),'Uneven sign-in buttons')
    check(login.querySelector('button[value=login]').nextElementSibling===$('other-login') && $('other-login').nextElementSibling===$('signup'),'Sign-in controls out of order')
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
    paste()
    check(!$('signup').hidden,'Register via invitation link')
    $('forget-invite').click()
    check($('signup').hidden && !pendingLink(),'Dismissed invitation retained')
    shareInvitation({id:uid(),invitation:code})
    check(form.querySelector('input').value===invite,'Not a pasteable invitation link')
    popup.close()
    for(const method of ['register','login','oauth','qr']){
        reset()
        paste()
        check(!$('invite-hint').hidden&&!$('signup').hidden,'Code should already be supplied')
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
    const original=request,requests=[]
    request=async(url,method,body)=>{
        check(url==='/workspaces/w/invitations'&&method==='POST','Unexpected invitation request')
        requests.push(body)
        return {id:'12345678',invitation:code,...(body.email?{email_sent:false}:{})}
    }
    const openInvite=()=>inviteCampaign('/workspaces/w',[['Library',workspaceOnly]])
    openInvite()
    check(!form.querySelector('[type=email]'),'Email unavailable without relay')
    popup.close()
    workspace.smtp_enabled=true
    for(const send of [false,true]){
        openInvite()
        const field=form.querySelector('[type=email]')
        field.value='guest@example.org'
        const submitter=send?form.lastElementChild:form.querySelector('.primary')
        await form.onsubmit({preventDefault(){},submitter})
        check(requests.at(-1).email===(send?'guest@example.org':undefined),'Email must be explicit')
        check(form.querySelector('input').value===invite,'Manual link unavailable')
        if(send)check(form.textContent.includes(tr('Email delivery unconfirmed. Share the link manually.')),'Missing delivery status')
        popup.close()
    }
    request=original
    expired=true
    paste()
    await until(()=>!pendingLink())
    check(!popup.open&&$('notice').textContent===tr('This invitation has expired or is unavailable.'),'Expired invitation')
}
await checkBrowser('Invitation sign-in and decisions',probe,{
    extra:['google','discord','facebook','oidc','qr'].map(key=>'login-'+key+'.svg')
})
