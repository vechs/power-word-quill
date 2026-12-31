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
    const queueJob=await seed(origin,password,['microphone','speaker'])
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
                if(name==='tour-graph' && width===390){
                    assert(await evaluate(`(()=>{
                        const labels=[...document.querySelectorAll('.graph-stage button.neighbour .excerpt')]
                        return labels.length>2 && labels.every(el=>el.clientWidth>=el.scrollWidth && el.getBoundingClientRect().height>0) &&
                            ['↔ Both directions','→ Outgoing','← Incoming'].every(label=>labels.some(el=>el.textContent===label))
                    })()`),'Graph cards pair each direction with readable text')
                }
                if(name.startsWith('tour-') && width===390){
                    assert(await evaluate(`(()=>{
                        const nav=document.querySelector('[data-section-tabs]')
                        const title=nav.querySelector('h2')
                        const links=[...nav.querySelectorAll('button[aria-pressed]')]
                        const actions=[...nav.querySelectorAll('button:not([aria-pressed])')]
                        return actions.every(b=>b.offsetTop>links[0].offsetTop && b.offsetTop===actions[0].offsetTop) &&
                            title.clientWidth>=title.scrollWidth && title.getBoundingClientRect().bottom<=links[0].getBoundingClientRect().top &&
                            links.length===3 && links.every(b=>Math.abs(b.offsetTop-links[0].offsetTop)<4)
                    })()`),name+' mobile campaign title and tabs')
                }
                if(name==='server-audio'){
                    assert(await evaluate(`(()=>{
                        const row=document.querySelector('.selected-track')
                        const track=row?.querySelector('strong')?.textContent
                        const other=document.querySelector('.audio-track:not(.selected-track)')
                        return document.querySelectorAll('.selected-track').length===1 &&
                            row.querySelector('.track-state[data-glyph]').textContent==='Selected' &&
                            document.querySelector('.audio-toggle').ariaLabel==='Play '+track &&
                            other.querySelector('button').ariaLabel==='Play '+other.querySelector('strong').textContent
                    })()`),'Track selection and Play action names match the transport')
                }
                if(name==='server-submission'){
                    assert(await evaluate(`(()=>{
                        const root=document.querySelector('[role=dialog]')
                        const disclosures=root.querySelectorAll('button[aria-expanded=false]')
                        const submit=root.querySelector('button[data-primary]')
                        return disclosures.length===2 && submit.getBoundingClientRect().bottom<=innerHeight &&
                            root.innerText.includes('complete recording') &&
                            !root.querySelector('input[type=number],input[type=datetime-local]')
                    })()`),'Optional worker settings start collapsed and the recording warning and submit action remain visible')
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
                if(['server-jobs','server-audio','server-foundry'].includes(name)){
                    const title=name.slice(7)
                    const bar='[data-section-tabs]'
                    const selected=await evaluate(`(()=>{
                        const links=[...document.querySelectorAll('${bar} button[aria-pressed]')]
                        return {
                            active: links.filter(b=>b.ariaPressed==='true').map(b=>b.textContent.toLowerCase()),
                            aligned:links.every(b=>Math.abs(b.offsetTop-links[0].offsetTop)<4)
                        }
                    })()`)
                    assert.deepEqual(selected,{active:[title],aligned:true},id)
                    if(width===390){
                        await activate(host,'Menu')
                        const current='[role=dialog] [aria-current=page]'
                        await wait(`document.querySelector('${current}')`)
                        assert.deepEqual(await evaluate(`[...document.querySelectorAll('${current}')].map(b=>b.textContent.toLowerCase())`),[title])
                        if(name==='server-jobs')await capture(out+'/server-menu-jobs-'+width+'.png')
                        await activate(host,'Close')
                        await wait('!document.querySelector("[role=dialog]")')
                    }
                }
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
            if(['graph','journal'].includes(route))await wait('document.body.innerText.includes("No visible entries yet.")')
            if(route==='workspace-admin')await wait('document.body.innerText.includes("Recording limit")')
            await pair('server-'+route)
            if(route==='workspace-admin'){
                assert(!await evaluate('document.body.innerText.includes("Copy workspace ID")'))
                await activate(host,'Refresh usage')
                await activate(host,'Advanced')
                await wait('document.body.innerText.includes("Copy workspace ID")')
                await pair('server-usage')
                await evaluate(`Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{
                    window.copiedID=/^[a-f0-9-]{36}$/i.test(text) && !document.body.innerText.includes(text)
                }}});true`)
                await activate(host,'Copy workspace ID')
                await wait('window.copiedID && document.body.innerText.includes("Copied.")')
            }
            if(route==='sessions'){
                for(const [label,name] of [['Campaign intelligence','intelligence'],['Review a range','evidence'],['Chapters & review','chapters']]){
                    const el=`document.querySelector('button[title="${label}"]')`
                    await wait(el+'?.disabled===false')
                    await evaluate(el+'.click()')
                    await wait('document.querySelector("[role=dialog]")')
                    await pair('server-'+name)
                    if(name==='chapters'){
                        await activate(host,'Mark first line')
                        await wait('document.querySelector("[role=dialog]")?.innerText.includes("Session marker")')
                        await pair('server-marker-draft')
                    }
                    await activate(host,'Close')
                    await wait('!document.querySelector("[role=dialog]")')
                }
            }
            if(route==='jobs'){
                await activate(host,'Submit a job')
                await wait('document.querySelector("[role=dialog]")')
                await pair('server-submission')
                const disclosure='document.querySelector("[role=dialog] button.disclosure[aria-expanded=false]")'
                for(const control of ['number','datetime-local']){
                    await evaluate(disclosure+'.click()')
                    await wait(`document.querySelector('[role=dialog] input[type=${control}]')`)
                }
                assert.equal(await evaluate('document.querySelectorAll("[role=dialog] button[aria-expanded=true]").length'),2)
                await pair('server-submission-options')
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
