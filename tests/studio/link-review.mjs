// Run after building dist/hybrid and the server. Only visible, enabled controls
// in the seeded owner + GM session count. Closed menus and record-specific
// actions are outside the navigation inventory, see quick-navigation.mjs.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'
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
    if(labels.includes('Return to session'))return 'restore-session'
    if(labels.includes('Campaign · Coast'))return 'choose-scope'
    if(labels.includes('Knowledge')&&labels.includes('Journal'))return 'parent-child'
    return 'route-alias'
}

async function ownerAsGM(host,origin,password){
    const {wait,evaluate,visit}=host
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const form=document.querySelector('#pwq-reader form')
        form.elements.username.value='admin'
        form.elements.password.value=${JSON.stringify(password)}
        form.requestSubmit()
    })()`)
    await wait('location.pathname==="/campaigns" && document.querySelector("main")?.innerText.includes("Beacon")')
    await visit(origin+'campaign-admin')
    await wait('/Become a GM|Step down as GM/.test(document.body.innerText)')
    if(await evaluate('document.body.innerText.includes("Become a GM")')){
        await activate(host,'Become a GM')
        const confirm='[...document.querySelectorAll("[role=dialog] button")].find(b=>b.textContent==="Become a GM")'
        await wait(confirm)
        await evaluate(confirm+'.click()')
        await wait('document.body.innerText.includes("Step down as GM")')
    }
}

// Use the same labelling and visibility rules for enumeration and activation.
// Do not write arbitrary control text, handles or record IDs to the report.
const controls=`[...document.querySelectorAll('#pwq-reader button:enabled,#pwq-reader a[href],#pwq-reader select:enabled')]
    .filter(el=>el.getClientRects().length && el.checkVisibility() && !el.closest('[inert]'))
    .map(el=>({el,label:(el.ariaLabel||el.title||el.textContent).trim()}))`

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
            await delay(150)
            assert.equal(await evaluate('location.pathname'),'/'+target,`${width} ${route} → ${label}`)
            await load()
        }
        overlaps.push({target,buttons,category:category(buttons)})
    }
    return {route,width,visible:labels.length,unnamed:labels.filter(label=>!label).length,
        overflow,mapped:[...destinations.values()].flat().length,overlaps}
}

const reports=[]
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password)
    await withBrowser(origin,async host=>{
        await ownerAsGM(host,origin,password)
        for(const width of widths){
            await host.call('Emulation.setDeviceMetricsOverride',{width,height:844,mobile:width<700,deviceScaleFactor:1})
            for(const route of routes)reports.push(await review(host,origin,route,width))
            const overlaps=reports.filter(page=>page.width===width).flatMap(page=>page.overlaps)
            console.log(width,'px',overlaps.length,'overlaps,',
                overlaps.filter(group=>group.category==='route-alias').length,'route aliases')
        }
    },1,180000)
})
await mkdir('dist/review',{recursive:true})
await writeFile('dist/review/link-review.json',JSON.stringify(reports,null,2)+'\n')
