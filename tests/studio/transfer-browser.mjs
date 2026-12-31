// Authorise every move through an isolated server and disposable campaign.
// No user data, clipboard, network file hosts or externally supplied accounts.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,fill,withPreviews} from './portal-host.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const out='dist/review/transfer'
await mkdir(out,{recursive:true})
for(const browser of [withBrowser,...(process.argv.includes('--firefox')?[withFirefox]:[])]){
    await withPreviews(async(origin,_,password)=>{
        await seed(origin,password)
        await browser(origin,async host=>{
            const {wait,evaluate,visit,call,capture}=host
            const pair=async name=>{
                if(browser!==withBrowser)return
                for(const [width,height] of [[390,844],[1360,850]]){
                    await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
                    await evaluate('document.fonts.ready.then(()=>true)')
                    await delay(180)
                    assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
                    await capture(out+'/'+name+'-'+width+'.png')
                }
            }
            await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
            await evaluate(`(()=>{
                const form=document.querySelector('#pwq-reader form')
                form.elements.username.value='admin'
                form.elements.password.value=${JSON.stringify(password)}
                form.requestSubmit()
            })()`)
            await wait('location.pathname==="/campaigns" && document.querySelector("main")?.innerText.includes("Beacon")')
            await visit(origin+'personal')
            await wait('document.querySelector(".note-page")')
            await activate(host,'New entry')
            await fill(host,'Title','Lantern signals')
            await fill(host,'Text','The beacon flashes twice for an incoming ferry.')
            await activate(host,'Save')
            const loaded='document.querySelector(".note-page h1")?.textContent==="Lantern signals" && !document.querySelector("[role=dialog]")'
            await wait(loaded)
            const checkSource=async (name,search)=>{
                assert.equal(await evaluate('document.querySelector(".transfer-heading h2").textContent'),'Source · '+name)
                assert.equal(await evaluate('document.querySelector(".notebook input[type=search]").placeholder'),search)
                assert.equal(await evaluate('document.querySelectorAll(".transfer-scopes [aria-pressed=true]").length'),1)
            }
            await checkSource('My knowledge','Search my knowledge')
            await pair('personal-entry')
            await evaluate(`(()=>{
                const q=document.querySelector('.notebook input[type=search]')
                q.value='absent'
                q.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            await wait('document.querySelector(".note-page").textContent.includes("No matching pages")')
            await activate(host,'Clear search')
            await wait(loaded)
            assert.equal(await evaluate('document.querySelector(".notebook input[type=search]").value'),'')
            for(const [target,scope] of [['Workspace · My campaigns','workspace'],['Campaign · Coast','transfer']]){
                await activate(host,'Promote to '+target)
                await wait('document.querySelector("[role=dialog] button[data-primary]")')
                const context=await evaluate('document.querySelector(".transfer-context").innerText')
                assert(context.includes('Destination · '+target))
                assert(context.includes('Audience · Only me'))
                assert(context.includes('Source · '+(scope==='transfer'?'Workspace · My campaigns':'My knowledge')))
                await pair('promote-'+scope)
                await activate(host,'Promote')
                await wait(loaded+' && location.pathname==="/'+scope+'"')
                await checkSource(target.split(' · ')[1],scope==='transfer'?'Search campaign pages':'Search workspace pages')
                await pair(scope+'-entry')
            }
            console.log(browser.name,'Personal, workspace and campaign promotions verified')
        })
    })
}
