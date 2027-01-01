import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(ok,reason)=>{if(!ok)throw Error(reason+' '+$('problem').textContent)}
    $('gate').hidden=true
    $('account').hidden=$('library').hidden=false
    const original=request
    const reader=uid()
    workspace={id:uid(),user_id:uid(),role:'owner',username:'robin'}
    selected={id:uid(),campaign_id:uid(),access:{copy:true}}
    const data={...selected,lines:[],references:[]}
    const writes=[]
    let profile={username:'robin',display_name:'',default_visibility:'private',version:0}
    let signouts=0,approve=true,defaultsAvailable=false
    answerDialogs(()=>approve)
    draw=async()=>{}
    request=async(path,method='GET',body)=>{
        if(path==='/logout'){signouts++;return}
        if(path==='/account/settings'){
            if(method==='PUT'){
                check(body.base===profile.version,'Wrong account version')
                profile={...profile,...body,version:body.base+1}
            }
            return {...profile}
        }
        if(path==='/collections/defaults?workspace='+workspace.id+'&campaign='+selected.campaign_id){
            if(!defaultsAvailable)throw Error('Policy unreachable')
            return {visibility:'private',clone:false,version:0,inherited:true}
        }
        if(path.includes('/members?'))return [{name:'Taylor',user_id:reader}]
        if(path===materialsPath() && method==='GET')return []
        if(path.startsWith(materialsPath()+'/') && method==='PUT'){writes.push(body);return}
        throw Error('Unexpected '+method+' '+path)
    }
    const menu=$('account-menu'),form=$('draft')
    const submit=()=>form.onsubmit({preventDefault(){}})
    $('manage').click()
    check(!menu.hidden && Array.from(menu.children,b=>b.textContent).join('/')==='Profile/Preferences/Security/Campaign transfers/Licenses/Sign out','Avatar menu')
    await [...menu.children].find(b=>b.textContent==='Licenses').onclick()
    const search=form.querySelector('input[type=search]')
    search.value='hAnDy'
    search.dispatchEvent(new Event('input'))
    check(form.querySelectorAll('details').length===1,'License search')
    form.querySelector('summary').click()
    check(form.querySelector('details[open]').textContent.includes('2025 CJ Pais'),'License attribution')
    $('close').click()
    $('manage').click()
    await menu.children[0].onclick()
    form.querySelector('input').value='Robin Lark'
    await submit()
    check($('manage').textContent==='RL','Avatar did not update')
    $('manage').click()
    await menu.children[1].onclick()
    form.querySelector('select').value='selected'
    await submit()
    let denied=false
    try{await materialForm(data)}catch(e){denied=e.message==='Policy unreachable'}
    check(denied&&!$('popup').open&&!writes.length,'Missing sharing policy opened a new draft')
    defaultsAvailable=true
    await materialForm(data)
    const selector=()=>form.querySelector('.note-destination select')
    const toggle=()=>form.querySelector('.note-destination button')
    const fill=title=>{
        form.querySelector('input:not([type])').value=title
        form.querySelector('textarea').value='The harbour'
    }
    check(selector().value==='selected'&&selector().options.length===4,'Default recipients')
    fill('Chart')
    form.querySelector('fieldset input').checked=true
    const scope=localScope()
    await submit()
    check(writes.length===1 && writes[0].recipients[0]===reader && (await privateNotes(scope)).length===0,'Server-first save')
    workspace.role='player'
    profile.default_visibility='gm'
    await materialForm(data)
    check(selector().options.length===3 && selector().value==='private','Non-GM audience fallback')
    await toggle().onclick()
    await toggle().onclick()
    check(!selector().parentElement.hidden && selector().value==='private','Returning to server changed audience')
    await toggle().onclick()
    check(toggle().title==='Private on this device'&&selector().parentElement.hidden,'Missing home state')
    fill('Diary')
    await submit()
    const [item]=await privateNotes(scope)
    check(item?.title==='Diary' && writes.length===1,'Local save reached server')
    const old=workspace.user_id
    workspace.user_id=uid()
    check(!(await privateNotes(localScope())).length,'Local note crossed account boundary')
    workspace.user_id=old
    await materialForm(data,item)
    check(toggle().disabled && toggle().title==='Private on this device','Local edit changed destination')
    fill('New title')
    await submit()
    check((await privateNotes(scope))[0].title==='New title' && writes.length===1,'Local edit')
    const switchAccount=switchTo
    switchTo=async space=>check(!space,'Unexpected workspace')
    const backend=request
    request=async path=>path==='/workspaces'?[]:backend(path)
    await start()
    check($('manage').textContent==='RL','Lost profile without workspace')
    request=backend
    switchTo=switchAccount
    approve=false
    await $('logout').onclick()
    check(!signouts && workspace,'Sign-out cancellation')
    approve=true
    await $('logout').onclick()
    check(signouts===1&&!workspace&&!$('gate').hidden,'Sign-out confirmation')
    sessionStorage.setItem('pwq.token','test')
    const previous=window.fetch
    try {
        for(const status of [403,503,401]){
            window.fetch=async()=>new Response('{}',{status})
            await original('/account').catch(()=>{})
            check(!!token()===(status!==401),'Incorrect session handling for '+status)
        }
    } finally {window.fetch=previous}
}

await checkBrowser('Profile',probe,{extra:['licenses.json'],options:['--window-size=390,760']})
