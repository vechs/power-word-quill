// Only synthetic grants, campaigns and dialogue on disposable local PostgreSQL.
import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {withPreviews} from './portal-host.mjs'

async function seed(origin,password) {
    let token
    async function request(path,method='GET',body) {
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const response=await fetch(origin+'api/v1'+path,{method,headers,body:JSON.stringify(body)})
        assert(response.ok,path+' '+response.status)
        return response.json()
    }
    token=(await request('/login','POST',{username:'admin',password})).token
    await request('/workspaces','POST',{name:'West Watch'})
    const spaces=await request('/workspaces')
    assert.equal(spaces.length,2)
    for(const [i,workspace] of spaces.entries()) {
        const campaign=id()
        for(const name of ['First bell','Second bell']) {
            await request('/workspaces/'+workspace.id+'/publish','PUT',{
                campaign_id:campaign,id:id(),campaign:['The Lantern Coast','The Shifting Hills'][i],
                name,live:false,revision:'1',operation_id:id(),base:0,references:[],
                lines:[{id:id(),speaker:'Alex',source:'Microphone',time:'19:00:00',notes:[],
                    text:name+' rings.',tag:'ic',actor:'Mara',recording_offset_ms:0}]
            })
        }
    }
}

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password)
    const targets=[[withBrowser,390],[withBrowser,1280]]
    if(process.argv.includes('--firefox'))targets.push([withFirefox,1280])
    for(const [browser,width] of targets)await browser(origin,async({call,evaluate,wait,capture})=>{
        if(browser===withBrowser)await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:width<700})
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector("#pwq-reader form")
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        const picker='document.querySelector(".campaign-picker .campaign-name")'
        const nav='document.querySelector(".campaign-drawer nav")'
        const results='document.querySelector(".campaign-drawer .picker-results")'
        await wait(picker)
        const initial=await evaluate(picker+'.textContent')
        const other=initial==='The Lantern Coast'?'The Shifting Hills':'The Lantern Coast'
        await evaluate(picker+'.click()')
        await wait(results+'?.querySelector("button[aria-expanded=false]")')
        assert(await evaluate(nav+'.textContent.includes("Personal")'))
        assert(!await evaluate(results+'.textContent.includes("First bell")'))
        assert(!await evaluate(results+'.textContent.includes('+JSON.stringify(other)+')'))
        await evaluate(results+'.querySelector("button[aria-expanded=false]").click()')
        await wait(results+'?.textContent.includes("Second bell")')
        assert(await evaluate(nav+'.scrollWidth<='+nav+'.clientWidth+1'))
        await capture('dist/campaign-picker-'+(browser===withBrowser?'chrome':'firefox')+'-'+width+'.png')
        await evaluate(`(()=>{
            const select=${nav}.querySelector('select')
            select.selectedIndex=1-select.selectedIndex
            select.dispatchEvent(new Event('change',{bubbles:true}))
        })()`)
        await wait(results+'?.textContent.includes('+JSON.stringify(other)+')')
        assert(!await evaluate(results+'.textContent.includes('+JSON.stringify(initial)+')'))
        assert(!await evaluate(results+'.textContent.includes("First bell")'))
        await evaluate(`(()=>{
            const field=${nav}.querySelector('input')
            field.value='second'
            field.dispatchEvent(new Event('input',{bubbles:true}))
        })()`)
        await wait(results+'?.textContent.includes("Second bell")')
        assert(!await evaluate(results+'.textContent.includes("First bell")'))
        await evaluate(results+'.querySelector(":scope > .picker-tier > button").click()')
        await wait('!'+nav+' && document.querySelector(".session-feed article")?.textContent.includes("Second bell rings.")')
        assert.equal(await evaluate(picker+'.textContent'),other)
        const edit='document.querySelector(".campaign-picker button.tool-icon:last-child")'
        assert.equal(await evaluate(edit+'.textContent'),'Campaign settings')
        assert(await evaluate(edit+'.hasAttribute("data-glyph")'))
        await evaluate(edit+'.click()')
        await wait('location.pathname.endsWith("/campaign-admin") && document.querySelector(".admin-page h1")?.textContent==='+JSON.stringify(other))
    })
})
