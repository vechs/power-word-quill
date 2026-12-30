// Real hybrid and classic browser routes, with disposable local data only.
// Run after building --hybrid and the local server. No persisted accounts.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const out='dist/review/layout'
await mkdir(out,{recursive:true})
const checks={}
await withPreviews(async(origin,demo,password)=>{
    const queueJob=await seed(origin,password)
    await withBrowser(origin,async host=>{
        const {wait,evaluate,call,visit,capture}=host
        const size=(width,height)=>call('Emulation.setDeviceMetricsOverride',{
            width,height,mobile:width<500,deviceScaleFactor:1
        })
        const pair=async name=>{
            for(const [width,height] of [[390,844],[1360,850]]){
                await size(width,height)
                await delay(280)
                await evaluate('document.fonts.ready.then(()=>true)')
                const id=name+'-'+width
                checks[id]=await evaluate(`(()=>{
                    const root=document.querySelector('#pwq-reader')||document.documentElement
                    const controls=Array.from(root.querySelectorAll('button:not([disabled])'))
                        .filter(b=>b.getClientRects().length && b.checkVisibility())
                    const unnamed=controls.filter(b=>!b.textContent.trim()&&!b.getAttribute('aria-label')&&!b.title)
                    return {overflow:root.scrollWidth>root.clientWidth+1,unnamed:unnamed.length}
                })()`)
                if(name==='server-board' && width===390){
                    const aligned=await evaluate(`(()=>{
                        const nav=document.querySelector('[data-knowledge-nav]')
                        const buttons=nav.querySelectorAll('button[aria-pressed]')
                        const y=n=>n.getBoundingClientRect().top
                        const search=nav.querySelector('.search-field')
                        const create=nav.querySelector('button[data-primary]')
                        return buttons.length===6 && [...buttons].every(b=>Math.abs(y(b)-y(buttons[0]))<5) &&
                            Math.abs(y(search)-y(create))<5
                    })()`)
                    assert(aligned,'Knowledge tabs and Find/Create should fit in two rows')
                }
                if(name==='server-evidence'){
                    const legible=await evaluate(`(()=>{
                        const names=document.querySelectorAll('.classification-options label > span')
                        return names.length===6 && [...names].every(name=>{
                            const text=name.firstChild
                            const range=new Range()
                            for(const word of text.data.matchAll(/\\S+/g)){
                                range.setStart(text,word.index)
                                range.setEnd(text,word.index+word[0].length)
                                if(range.getClientRects().length!==1)return false
                            }
                            return true
                        })
                    })()`)
                    assert(legible,'Classification names must wrap between words')
                }
                await capture(out+'/'+id+'.png')
            }
            console.log(name)
            await writeFile(out+'/checks.json',JSON.stringify(checks,null,2))
        }
        const ready=()=>wait('document.querySelector("#pwq-loading")?.hidden && document.querySelector("#pwq-reader main")')
        const tab=async label=>{
            const el=`Array.from(document.querySelectorAll('.section-tabs button')).find(el=>el.textContent===${JSON.stringify(label)})`
            await wait(el+'!=null')
            await evaluate(el+'.click()')
            await wait(el+'.classList.contains("active")')
        }
        const login=async selector=>{
            await wait(selector)
            await evaluate(`(()=>{
                const f=${selector}
                f.elements.username.value="admin"
                f.elements.password.value=${JSON.stringify(password)}
                f.requestSubmit()
            })()`)
        }
        await visit(origin+'?classic=1')
        await wait('document.querySelector("#login")')
        await pair('classic-signin')
        await visit(origin)
        await login('document.querySelector("#pwq-reader form")')
        await wait('location.pathname==="/campaigns" && document.querySelector("main")?.innerText.includes("Beacon")')
        await pair('server-campaigns')
        for(const route of ['jobs','audio','sessions','foundry','notebook','journal','board','graph','timeline','prepare',
            'personal','workspace','transfer','settings','workspace-admin','campaign-admin','preferences']){
            await visit(origin+route)
            await ready()
            await wait('location.pathname==="/'+route+'"')
            if(route==='jobs'){
                await wait('document.querySelector(".refresh-action") && document.body.innerText.includes("No recent jobs")')
                // A separate API client enqueues the job. The empty queue has
                // a one-minute fallback, so this must arrive over the socket.
                await queueJob()
                await wait('document.querySelector("main")?.innerText.includes("queued")')
            }
            await pair('server-'+route)
            if(route==='sessions'){
                for(const [label,name] of [['Campaign intelligence','intelligence'],['Review a range','evidence'],['Chapters & review','chapters']]){
                    const el=`document.querySelector('button[title="${label}"]')`
                    await wait(el+'?.disabled===false')
                    await evaluate(el+'.click()')
                    await wait('document.querySelector("[role=dialog]")')
                    await pair('server-'+name)
                    await activate(host,'Close')
                    await wait('!document.querySelector("[role=dialog]")')
                }
            }
            if(route==='jobs'){
                await activate(host,'Submit a job')
                await wait('document.querySelector("[role=dialog]")')
                await pair('server-submission')
            }
        }
        for(const label of ['Theme','Hotkeys','Playback']){
            await activate(host,label)
            await pair('server-preferences-'+label.toLowerCase())
        }
        for(const route of ['sessions','notebook','journal','board','graph','timeline','prepare']){
            await visit(demo+'/'+route+'#pwq-demo')
            await ready()
            await wait('location.pathname==="/demo/'+route+'"')
            await pair('tour-'+route)
        }
        await visit(demo+'?classic=1#pwq-demo')
        for(const name of ['Transcript','Notebook','Graph','Timeline','Board']){
            await tab(name)
            await pair('classic-tour-'+name.toLowerCase())
        }
        await visit(origin+'?classic=1')
        await wait('document.querySelector("#sessions button")')
        await pair('classic-campaigns')
        await evaluate('Array.from(document.querySelectorAll("#sessions button")).find(el=>el.textContent==="Beacon").click()')
        for(const name of ['Transcript','Notebook','Knowledge','Foundry','Audio','Jobs']){
            await tab(name)
            await pair('classic-'+name.toLowerCase())
        }
    })
})
for (const [name,result] of Object.entries(checks)) {
    assert.equal(result.overflow,false,name+' exceeds the viewport')
    assert.equal(result.unnamed,0,name+' contains an unnamed action')
}
