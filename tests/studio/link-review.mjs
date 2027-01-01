// Recreate the original 19-route owner inventory. Separately exercise menus,
// drawers, restricted routes and the audience-specific creation entry points.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews} from './portal-host.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR ||= 'dist/hybrid'
const widths=[1360,390]
const routes=[
    'campaigns','sessions','notebook','journal','board','graph','timeline','prepare',
    'transfer','personal','workspace','wizard','foundry','audio','jobs','settings',
    'campaign-admin','workspace-admin','preferences',
]
// Accessible labels are candidate destinations only. Test every suspected
// overlap by activating each of its controls from a fresh copy of that page.
const targets=new Map(Object.entries({
    Libraries:'personal','Campaign settings':'campaign-admin',Home:'campaigns',
    Sessions:'sessions',Notebook:'notebook',Knowledge:'journal',Foundry:'foundry',
    'Campaign wizard':'wizard',Jobs:'jobs',Journal:'journal',Board:'board',
    Graph:'graph',Timeline:'timeline',Transfer:'transfer',Prepare:'prepare',
    'Workspace settings':'workspace-admin','My knowledge':'personal',
    'Workspace · My campaigns':'workspace','Campaign · Coast':'transfer',
    'Campaign Library':'wizard','Return to session':'sessions',
}))

// A shared path does not imply an identical action. A specific session
// restores a selection, and Transfer can change the active source scope.
function category(labels){
    if(labels.length!==2)return 'route-alias'
    if(labels.includes('Campaign Library')&&labels.includes('Campaign wizard'))return 'scoped-library'
    if(labels.includes('Return to session')&&labels.includes('Sessions'))return 'restore-session'
    if(labels.includes('Campaign · Coast')&&labels.includes('Transfer'))return 'choose-scope'
    if(labels.includes('Knowledge')&&labels.includes('Journal'))return 'parent-child'
    return 'route-alias'
}

async function signIn(host,origin,password,username){
    const {wait,evaluate,visit}=host
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const form=document.querySelector('#pwq-reader form')
        form.elements.username.value=${JSON.stringify(username)}
        form.elements.password.value=${JSON.stringify(password)}
        form.requestSubmit()
    })()`)
    await wait('location.pathname==="/campaigns" && document.querySelector("main")?.innerText.includes("Beacon")')
    if(username!=='admin')return
    await visit(origin+'campaign-admin')
    await wait('document.body.innerText.includes("Session access")')
    assert(!await evaluate('/Become a GM|Step down as GM/.test(document.body.innerText)'))
}

// Use the same labelling and visibility rules for enumeration and activation.
// Do not write arbitrary control text, handles or record IDs to the report.
const controls=`[...document.querySelectorAll('#pwq-reader button:enabled,#pwq-reader a[href],#pwq-reader select:enabled')]
    .filter(el=>el.getClientRects().length && el.checkVisibility() && !el.closest('[inert]'))
    .map(el=>({el,label:(el.ariaLabel||el.title||el.textContent).trim().replace(/^Return to session · Beacon$/, 'Return to session')}))`

async function review(host,origin,route,width){
    const {visit,wait,evaluate}=host
    async function load(){
        await visit(origin+route)
        await wait('document.querySelector("[data-section-tabs]")')
        await delay(250)
        assert.equal(await evaluate('location.pathname'),'/'+route)
    }
    await load()
    const labels=await evaluate(controls+'.map(item=>item.label)')
    const overflow=await evaluate('document.documentElement.scrollWidth>innerWidth+1')
    const destinations=new Map()
    for(const label of labels){
        // Audio inside Sessions opens an inspector rather than a new page.
        const target=label==='Audio'&&route==='audio'?'audio':targets.get(label)
        if(!target)continue
        if(!destinations.has(target))destinations.set(target,[])
        destinations.get(target).push(label)
    }
    assert(destinations.size>0,'Missing navigation on '+route+' at '+width)
    const overlaps=[]
    for(const [target,buttons] of destinations){
        if(buttons.length<2)continue
        for(const [index,label] of buttons.entries()){
            const occurrence=buttons.slice(0,index).filter(previous=>previous===label).length
            const match=controls+`.filter(item=>item.label===${JSON.stringify(label)})[${occurrence}]`
            await wait(match+'!=null')
            await evaluate(match+'.el.click()')
            const expected=label==='Knowledge'?route:target
            await wait('location.pathname==='+JSON.stringify('/'+expected))
            if(target==='wizard'){
                await wait('document.querySelector(".wizard-header h2")?.textContent==='+JSON.stringify(label))
            }
            if(label==='Return to session')await wait('document.body.innerText.includes("Two bells.")')
            await load()
        }
        overlaps.push({target,buttons,category:category(buttons)})
    }
    return {route,width,visible:labels.length,unnamed:labels.filter(label=>!label).length,
        overflow,mapped:[...destinations.values()].flat().length,overlaps}
}

// Dialogs and the synthetic campaign selector have actions beyond page routes.
// Count these separately to preserve the baseline route inventory.
const menuTargets=new Map([...targets,...Object.entries({
    Preferences:'preferences',Profile:'profile',Security:'security',Licenses:'licenses',
    'Campaign transfers':'campaign-transfers','Plan and usage':'usage','Sign out':'signout',
    'Personal · My knowledge':'personal',Personal:'personal',Workspace:'workspace',
    Coast:'campaign-home','New Campaign':'new-campaign','Sessions · Coast':'expand-sessions',
    'Quick navigation':'quick-navigation','Open editor':'editor',
})])
const reports=[],surfaces=[]
async function menus(host,origin,width,role){
    const {evaluate,visit,wait}=host
    const root='document.querySelector("#pwq-reader")'
    async function inspect(name,trigger,container){
        await visit(origin+'sessions')
        await wait('location.pathname==="/sessions" && document.querySelector("[data-section-tabs]")')
        await wait(trigger)
        await evaluate(trigger+'.click()')
        await wait(container)
        await delay(100)
        const labels=await evaluate(controls+'.filter(({el})=>('+container+').contains(el)).map(x=>x.label)')
        const links=await evaluate(controls+'.filter(({el})=>('+container+').contains(el)&&el.tagName!=="SELECT").map(x=>x.label)')
        const mapped=links.filter(label=>menuTargets.has(label)).map(label=>menuTargets.get(label))
        assert(mapped.length>0,role+' missing destinations in '+name)
        if(name==='account')assert(mapped.includes('preferences'))
        if(name==='campaign')assert(mapped.includes('personal')&&mapped.includes('campaign-home'))
        assert(labels.length>0 && labels.every(Boolean),name+' has unnamed actions')
        assert.equal(new Set(mapped).size,mapped.length,role+' duplicate menu route in '+name)
        assert(!labels.includes('Campaign wizard')||role==='owner',role+' has owner-only action')
        surfaces.push({role,width,name,visible:labels.length,mapped:mapped.length})
    }
    await inspect('account',root+'.querySelector(".avatar")',root+'.querySelector("[data-account-menu]")')
    await inspect('campaign',root+'.querySelector(".campaign-name")',root+'.querySelector(".campaign-drawer nav")')
    if(width<700)await inspect('phone menu',controls+'.find(x=>x.label==="Menu")?.el',root+'.querySelector(".side-menu")')
    await visit(origin+'sessions')
    await wait('document.querySelector("[data-section-tabs]")')
    const labels=await evaluate(controls+'.map(x=>x.label)')
    assert.equal(labels.includes('Campaign wizard'),role==='owner'&&width>700)
    if(role!=='owner'){
        assert(!labels.includes('Campaign settings'))
        await visit(origin+'wizard')
        await wait('document.querySelector("[data-section-tabs]")')
        assert(!await evaluate('Boolean(document.querySelector(".wizard-workspace"))'))
        assert.notEqual(await evaluate('location.pathname'),'/wizard')
    }
}
async function addMembers(origin,password){
    async function api(path,token,body){
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const response=await fetch(origin+'api/v1'+path,{headers,method:body?'POST':'GET',body:JSON.stringify(body)})
        assert(response.ok,path+' '+response.status)
        return response.json()
    }
    const {token}=await api('/login',null,{username:'admin',password})
    const [space]=await api('/workspaces',token)
    const path='/workspaces/'+space.id
    const [campaign]=await api(path+'/campaigns',token)
    for(const role of ['editor','player']){
        const invite=await api(path+'/invitations',token,{role,campaign_id:campaign.id})
        await api('/register',null,{...invite,username:'audit'+role,password})
    }
}
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password)
    await addMembers(origin,password)
    for(const role of ['owner','editor','player']){
        await withBrowser(origin,async host=>{
            await signIn(host,origin,password,role==='owner'?'admin':'audit'+role)
            for(const width of widths){
                await host.call('Emulation.setDeviceMetricsOverride',{width,height:844,mobile:width<700,deviceScaleFactor:1})
                console.log(role,width,"auditing menus")
                await menus(host,origin,width,role)
                const allowed=role==='owner'?routes:routes.filter(r=>!['wizard','workspace'].includes(r)&&!(r==='jobs'&&role==='player'))
                for(const route of allowed){
                    const page=await review(host,origin,route,width)
                    if(role==='owner')reports.push(page)
                    else surfaces.push({role,...page})
                }
                console.log(role,width,'px',allowed.length,'routes verified')
            }
        },1,240000)
    }
})
await mkdir('dist/review',{recursive:true})
await writeFile('dist/review/link-review.json',JSON.stringify(reports,null,2)+'\n')
await writeFile('dist/review/navigation-grants.json',JSON.stringify(surfaces,null,2)+'\n')
const pages=[...reports,...surfaces.filter(r=>r.route)]
for(const page of pages){
    assert.equal(page.unnamed,0,page.route+' unnamed')
    assert(!page.overflow,page.route+' overflows')
    assert.deepEqual(page.overlaps.filter(o=>o.category==='route-alias'),[],(page.role||'owner')+' '+page.width+' '+page.route)
}
console.log(pages.length,'role and width combinations without redundant route pairs')
