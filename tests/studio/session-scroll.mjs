// The server returns the authorised transcript once. Only the rendered window moves.
import assert from 'node:assert/strict'
import {setTimeout as delay} from 'node:timers/promises'
import {seed} from './session-fixture.mjs'
import {withFirefox} from './firefox.mjs'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    const total=process.argv.includes('--long')?2564:150
    await seed(origin,password,[],undefined,{lineCount:total})
    const browsers=process.argv.includes('--firefox')?[withBrowser,withFirefox]:[withBrowser]
    for(const browser of browsers)await browser(origin,async({evaluate,wait,call,capture,resize})=>{
        if(resize)await resize(390,844)
        else {
            await call('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
            await call('Emulation.setTouchEmulationEnabled',{enabled:true})
        }
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector('#pwq-reader form')
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await activate({evaluate,wait},'Sessions')
        const reader='document.querySelector("#pwq-reader")'
        const rows='[...document.querySelectorAll(".session-feed article")]'
        const transcript=rows+'.map(e=>Number(e.querySelector(".dialogue-text").textContent.split(" ")[1]))'
        async function expectWindow(first) {
            await wait(transcript+'[0]==='+first)
            assert.deepEqual(await evaluate(transcript),Array.from({length:Math.min(64,total-first+1)},(_,i)=>first+i))
        }
        await expectWindow(1)
        assert(!await evaluate(reader+'.innerText.includes("Next page")'))
        if(!resize)await capture('dist/mobile-session-390.png')
        // Scroll right up to a boundary, then check the same dialogue remains
        // under the finger while the opposite end is retired.
        async function move(forward,first){
            const position=forward?'r.scrollHeight-r.clientHeight-70':'30'
            const anchor=await evaluate(`(()=>{
                const r=${reader}
                r.scrollTop=${position}
                const card=${rows}.find(c=>c.getBoundingClientRect().bottom>innerHeight/2)
                return [card.dataset.control,card.getBoundingClientRect().top]
            })()`)
            await expectWindow(first)
            await delay(100)
            const top=await evaluate(rows+'.find(c=>c.dataset.control==="'+anchor[0]+'")?.getBoundingClientRect().top')
            assert(Math.abs(top-anchor[1])<=2,'reading position moved from '+anchor[1]+' to '+top)
        }
        let start=1
        while(start+63<total){
            start+=32
            await move(true,start)
        }
        await evaluate(reader+'.scrollTop='+reader+'.scrollHeight')
        await delay(150)
        await expectWindow(start)
        assert(!await evaluate('document.querySelector(".feed-later")'))
        while(start>1){
            start-=32
            await move(false,start)
        }
        assert(!await evaluate('document.querySelector(".feed-earlier")'))
        if(!resize){
            await call('Emulation.setEmulatedMedia',{features:[{name:'prefers-reduced-motion',value:'reduce'}]})
            assert.equal(await evaluate('getComputedStyle(document.querySelector(".feed-later"),"::before").animationName'),'none')
            // One ordinary upward swipe must be enough to cross the old page
            // break. The user should never need a second swipe or a button.
            await evaluate(reader+'.scrollTop='+reader+'.scrollHeight-'+reader+'.clientHeight-455')
            await delay(180)
            const touch=(type,y)=>call('Input.dispatchTouchEvent',{type,touchPoints:y?[{x:115,y}]:[]})
            await touch('touchStart',695)
            for(let i=1;i<=14;i++){
                await touch('touchMove',695-i*23)
                await delay(28)
            }
            await touch('touchEnd')
            await expectWindow(33)
            await evaluate(rows+'[31].scrollIntoView({block:"center"})')
            await delay(180)
            await capture('dist/continuous-390.png')
            await call('Emulation.setDeviceMetricsOverride',{width:1280,height:844,deviceScaleFactor:1,mobile:false})
            await wait(reader+'.innerText.includes("Next page")')
            assert(!await evaluate('document.querySelector(".feed-edge")'))
        }
        console.log(browser.name+' '+total+' rows, bidirectional scroll and stable reading position passed')
    },browser===withFirefox?{emulateViewport:true}:1)
})
