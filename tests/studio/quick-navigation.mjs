// Navigate the real shell on both sides of its compact breakpoint.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await mkdir('dist/review',{recursive:true})
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password)
    await withBrowser(origin,async host=>{
        const {wait,call,capture,evaluate,visit}=host
        await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const form=document.querySelector('#pwq-reader form')
            form.elements.username.value='admin'
            form.elements.password.value=${JSON.stringify(password)}
            form.requestSubmit()
        })()`)
        await wait('location.pathname==="/campaigns" && document.querySelector("main")?.innerText.includes("Beacon")')
        for(const width of [1360,390]){
            await call('Emulation.setDeviceMetricsOverride',{width,height:844,mobile:width<700,deviceScaleFactor:1})
            await visit(origin+'sessions')
            await wait('document.querySelector("article")')
            if(width<700){
                await activate(host,'Menu')
                await activate(host,'Quick navigation')
            }else{
                for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key:'k',code:'KeyK',modifiers:2,windowsVirtualKeyCode:75})
            }
            await wait('document.querySelector(".page-palette input")')
            await delay(200)
            assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'))
            assert.deepEqual(await evaluate(`[...document.querySelectorAll('.page-palette .menu-destination:not([data-glyph])')].map(b=>b.textContent)`),[])
            await capture('dist/review/quick-navigation-'+width+'.png')
            await evaluate(`(()=>{
                const field=document.querySelector('.page-palette input')
                field.value='graph'
                field.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            await wait('document.querySelectorAll(".page-palette .menu-destination").length===1')
            await evaluate('document.querySelector(".page-palette .menu-destination").click()')
            await wait('location.pathname==="/graph" && !document.querySelector(".page-palette")')
            assert.equal(await evaluate('location.search+location.hash'),'')
        }
    })
})
