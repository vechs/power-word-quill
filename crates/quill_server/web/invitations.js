// Hold only a fixed, same-origin invitation destination in this tab. Never
// forward an invitation or a caller-supplied redirect to a sign-in provider.
const inviteKey='pwq.invite'+serverBase(), oauthKey='pwq.browser-proof'+serverBase()
const pendingLink=()=>sessionStorage.getItem(inviteKey)
const invitationUrl=code=>location.origin+serverBase()+'/#invite='+code
function invitationCode(value){
    const input=value.trim(),prefix=invitationUrl('')
    return input.startsWith(prefix)?input.slice(prefix.length):input
}
function shareInvitation({id,invitation,email_sent}){
    const add=modal(tr('Single-use invitation'),tr('Done'),()=>{})
    const link=add(tr('Invitation link'),invitationUrl(invitation))
    if(typeof email_sent==='boolean')link.parentElement.before(el('p',email_sent?
        tr('Invitation accepted by the mail relay.'):tr('Email delivery unconfirmed. Share the link manually.')))
    link.readOnly=true
    const copy=button(tr('Copy link'),async()=>{
        link.select()
        if(navigator.clipboard) {
            await navigator.clipboard.writeText(link.value)
            copy.textContent=tr('Copied')
        }
    })
    link.parentElement.after(copy)
    const code=add(tr('Invitation code'),invitation)
    code.readOnly=true
    code.parentElement.after(el('small',tr('Expires in 24 hours')+' · #'+id.slice(0,8)))
    link.focus()
    link.select()
}
let openRegistration=false
function registrationPolicy(config){
    openRegistration=config.require_invitation===false
    if(config.factor)$('factor-login').hidden=false
    $('signup').hidden=!openRegistration && !pendingLink()
}
function rememberInvitation(code){
    invitePeer?.close()
    invitePeer=null
    if(code)sessionStorage.setItem(inviteKey,code)
    else sessionStorage.removeItem(inviteKey)
    $('invite-hint').hidden=!code
    $('signup').hidden=!openRegistration && !code
    $('review-invite').hidden=!code
}
async function joinedWorkspace(result){
    $('popup').close()
    await start(result.id)
    if(result.campaign && workspace?.id===result.id && !sessionStorage.getItem('pwq.qr'+serverBase())){
        const joined=catalog.sessions.find(row=>row.campaign_id===result.campaign)
        if(joined && campaignRole(result.campaign)!=='viewer' && typeof playerCharacters==='function')
            await playerCharacters(result.campaign,joined.campaign)
    }
}
async function reviewInvitation(){
    const invitation=pendingLink(),epoch=accountNumber
    const peer=token()?null:invitePeer
    if(!invitation || (!token()&&!peer) || $('popup').open)return
    const valid=()=>epoch===accountNumber&&invitation===pendingLink()&&(peer?peer===invitePeer&&!token():token())
    let info
    try{info=peer?await peerRequest(peer,'preview',invitation):await request('/join/preview','POST',{invitation})}
    catch(error){
        if(error.status!==404 || !valid())throw error
        rememberInvitation(null)
        notice(tr('This invitation has expired or is unavailable.'))
        return
    }
    if(!valid() || $('popup').open)return
    const form=$('draft')
    let busy=false
    async function decide(accept){
        if(!valid() || busy || !form.contains(decline))return false
        busy=true
        acceptButton.disabled=decline.disabled=true
        try{
            const result=peer?await peerRequest(peer,accept?'accept':'decline',invitation):await request(accept?'/join':'/join/decline','POST',{invitation})
            if(!valid())return false
            rememberInvitation(null)
            if(form.contains(decline))$('popup').close()
            if(accept&&peer)notice(tr('Invitation accepted. Return to your signed-in tab.'))
            else if(accept)await joinedWorkspace(result)
            else notice(tr('Invitation declined.'))
        }catch(error){
            if(valid() && [403,404].includes(error.status)){
                if(error.status===404)rememberInvitation(null)
                throw Error(tr('This invitation has expired or is unavailable.'))
            }
            throw error
        }finally{busy=false;acceptButton.disabled=decline.disabled=false}
        return false
    }
    modal(info.campaign?tr('Campaign invitation'):tr('Workspace invitation'),tr('Accept'),()=>decide(true))
    const acceptButton=form.lastElementChild,decline=button(tr('Decline'),()=>decide(false))
    const scope=info.campaign_id===workspaceOnly?tr('Workspace only'):
        info.campaign||tr('All current and future campaigns')
    const role=({player:tr('Player'),viewer:tr('Viewer'),editor:tr('Editor'),gm:tr('GM')})[info.role]
    form.prepend(el('p','@'+info.username,'kicker'),el('strong',info.workspace),el('p',scope+' · '+role))
    if(info.hold_sessions)acceptButton.before(el('p',tr('Notebook only until configured'),'muted'))
    acceptButton.before(el('p',tr('Expires')+' · '+new Date(info.expires).toLocaleString(),'muted'),decline)
    decline.focus()
}
function finishBrowserLogin(result,qr=false){
    sessionStorage.removeItem(oauthKey)
    if(qr) sessionStorage.setItem('pwq.qr'+serverBase(),'1')
    else sessionStorage.removeItem('pwq.qr'+serverBase())
    sessionStorage.setItem('pwq.token'+serverBase(),result.token)
    $('login').reset()
    notice('')
    return start()
}
async function browserProof(){
    const encode=data=>btoa(String.fromCharCode(...new Uint8Array(data))).replaceAll('+','-').replaceAll('/','_').replaceAll('=','')
    const verifier=encode(crypto.getRandomValues(new Uint8Array(32)))
    const challenge=encode(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier)))
    return {challenge,verifier}
}
async function scanSignIn(){
    const epoch=accountNumber
    const card=el('section',null,'login-qr')
    modal(tr('QR login'),tr('Cancel'),()=>{})
    $('draft').prepend(card)
    const current=()=>!token()&&epoch===accountNumber&&$('popup').open&&card.isConnected
    const {verifier,challenge}=await browserProof()
    const {width,pixels,id}=await request('/browser/qr','POST',{challenge,origin:location.origin})
    if(!current())return
    const canvas=el('canvas')
    canvas.width=canvas.height=(width+8)*6
    const ctx=canvas.getContext('2d')
    ctx.fillStyle='#fff'
    ctx.fillRect(0,0,canvas.width,canvas.height)
    ctx.fillStyle='#000'
    for(let i=0;i<pixels.length;i++)if(pixels[i]==='1')ctx.fillRect((i%width+4)*6,(Math.floor(i/width)+4)*6,6,6)
    card.append(el('p',tr('Scan with PWQ on your phone and compare the code before approving.')),canvas,el('strong',id.slice(0,8).toUpperCase()))
    while(current()){
        await new Promise(resolve=>setTimeout(resolve,2000))
        if(!current())return
        let reply
        try{reply=await request('/browser/exchange','POST',{method:'qr',id,verifier})}
        catch(error){
            if(!current())return
            if(error.status===401)throw Error(tr('Sign-in expired. Please try again.'))
            throw error
        }
        if(!reply.pending && current()){
            $('popup').close()
            await finishBrowserLogin(reply,true)
            return
        }
    }
}
async function providerSignIn(provider){
    const {verifier,challenge}=await browserProof()
    const {url}=await request('/browser/oauth/'+provider,'POST',{challenge})
    if(token())return
    sessionStorage.setItem(oauthKey,verifier)
    location.assign(url)
}
async function returnFromProvider(code){
    const verifier=sessionStorage.getItem(oauthKey)
    sessionStorage.removeItem(oauthKey)
    if(code==='unlinked')throw Error(tr('Sign in with your password and link this provider first.'))
    if(!verifier||!/^[a-f0-9]{64}$/.test(code))throw Error(tr('Sign-in expired. Please try again.'))
    const result=await request('/browser/exchange','POST',{method:'oauth',code,verifier})
    await finishBrowserLogin(result)
}
function captureInvite(){
    if(!location.hash.startsWith('#invite='))return false
    const code=location.hash.slice(8)
    history.replaceState(null,'',location.pathname)
    if(!/^[a-f0-9]{64}$/.test(code)){
        rememberInvitation(null)
        notice(tr('This invitation has expired or is unavailable.'))
        return false
    }
    rememberInvitation(code)
    return true
}
function showProviders(enabled){
    const controls=$('providers')
    controls.replaceChildren()
    // Discovery controls availability, never labels, image locations or order.
    const options=[
        ['google',tr('Sign in with Google')],
        ['discord',tr('Sign in with Discord')],
        ['facebook',tr('Sign in with Facebook')],
        ['oidc',tr('Single sign-on')],
        ['qr',tr('QR login')]
    ]
    for(const [key,label] of options){
        if(key!=='qr'&&!enabled.includes(key))continue
        const choice=button(label,key==='qr'?scanSignIn:()=>providerSignIn(key),'login-'+key)
        const image=el('img')
        image.alt=''
        image.width=image.height=20
        image.src=serverBase()+'/login-'+key+'.svg'
        choice.prepend(image)
        controls.append(choice)
    }
    $('other-login').hidden=false
}
function mountInvitations(){
    if(!inviteTabs)connectInviteTabs()
    const fragment=location.hash
    rememberInvitation(pendingLink())
    captureInvite()
    $('review-invite').onclick=()=>reviewInvitation().catch(report)
    $('forget-invite').onclick=()=>rememberInvitation(null)
    window.addEventListener('hashchange',()=>{
        if(!captureInvite())return
        if(!token())return findInviteTab()
        if($('popup').open){
            $('popup').addEventListener('close',()=>reviewInvitation().catch(report),{once:true})
        }else reviewInvitation().catch(report)
    })
    // Invitation links still work when discovery fails or registration is gated.
    request('/registration').then(registrationPolicy).catch(()=>{})
    if(crypto.subtle && $('other-login').hidden){
        showProviders([])
        request('/browser/providers').then(({enabled})=>{
            if(Array.isArray(enabled))showProviders(enabled)
        }).catch(()=>{})
    }
    if(fragment.startsWith('#signin=')){
        history.replaceState(null,'',location.pathname)
        if(!token())return returnFromProvider(fragment.slice(8)).catch(report)
    }
    if(token())return start().catch(report)
    findInviteTab()
}

// A new tab may ask a live tab to review a link. The existing tab performs
// only these three actions and binds them to the same account and invitation.
let inviteTabs,invitePeer
function connectInviteTabs(){
    if(!globalThis.SharedWorker)return
    try{
        inviteTabs=new SharedWorker(serverBase()+'/invitation-tabs.js').port
    }catch{return}
    inviteTabs.onmessage=({ports})=>{
        const channel=ports[0],secret=token(),epoch=accountNumber
        if(!secret){channel.postMessage(null);return}
        const current=()=>epoch===accountNumber&&secret===token()
        channel.postMessage(true)
        let code,responded=false
        const timer=setTimeout(()=>channel.close(),300000)
        channel.onmessage=async({data})=>{
            if(!current()||responded)return channel.postMessage({status:401})
            const {action,invitation}=data
            if(!/^[a-f0-9]{64}$/.test(invitation))return
            const preview=action==='preview'
            if(preview?code!==undefined:(!['accept','decline'].includes(action)||invitation!==code))return
            responded=true
            try{
                const result=await request(preview?'/join/preview':action==='accept'?'/join':'/join/decline','POST',{invitation})
                if(!current())return channel.postMessage({status:401})
                if(preview){code=invitation;responded=false}
                channel.postMessage({result})
                if(action==='accept'){
                    // Never navigate away from unsaved work in the original tab.
                    if(!$('popup').open)await start(result.id)
                    else notice(tr('Invitation accepted. Reload to see your workspace.'))
                }
            }catch(error){channel.postMessage({status:error.status||500})}
            finally{if(responded){clearTimeout(timer);channel.close()}}
        }
    }
    window.addEventListener('pagehide',()=>inviteTabs.postMessage('leave'))
    window.addEventListener('pageshow',()=>{if(token())inviteTabs.postMessage('ready')})
}
function peerRequest(peer,action,invitation){
    return new Promise((resolve,reject)=>{
        const timeout=setTimeout(()=>reject(Error(tr('Sign-in expired. Please try again.'))),10000)
        peer.onmessage=({data})=>{
            clearTimeout(timeout)
            if(data.status)reject(Object.assign(Error(tr('Sign-in expired. Please try again.')),{status:data.status}))
            else resolve(data.result)
        }
        peer.postMessage({action,invitation})
    })
}
function findInviteTab(){
    const code=pendingLink()
    if(!inviteTabs||token()||!code)return
    const {port1,port2}=new MessageChannel()
    port1.onmessage=({ports})=>{
        port1.close()
        if(!ports[0]||token()||$('popup').open||pendingLink()!==code||$('login').contains(document.activeElement))return
        invitePeer=ports[0]
        reviewInvitation().catch(report)
    }
    inviteTabs.postMessage('find',[port2])
}
