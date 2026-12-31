// Classic mode retains an independent, local-only demo and a server library.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {withPreviews} from './portal-host.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const out='dist/review/classic'
await mkdir(out,{recursive:true})
await withPreviews(async(origin,demo,password)=>{
    await seed(origin,password)
    for(const engine of [withBrowser,withFirefox]){
        const options=engine===withFirefox?{emulateViewport:true}:1
        const check=async(url,single)=>engine(url+'?classic=1'+(single?'#pwq-demo':''),async host=>{
            const {wait,evaluate,call,capture,key,resize}=host
            const browser=call?'chrome':'firefox'
            const size=async width=>{
                const height=844
                if(call)await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1.25})
                else await resize(width,height,1.25)
                await wait('innerWidth==='+width)
            }
            const snapshot=async(name,w)=>{
                await evaluate('document.fonts.ready.then(()=>true)')
                await delay(140)
                await capture(out+'/'+browser+'-'+name+'-'+w+'.png')
                assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
            }
            const press=async(enter)=>{
                if(key)return key(enter?'\uE007':'\uE00C')
                for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{
                    type,key:enter?'Enter':'Escape',windowsVirtualKeyCode:enter?13:27,
                    text:type==='keyDown'&&enter?'\r':''
                })
            }
            const toggle='document.getElementById("choose-session")'
            const panel='document.getElementById("session-picker")'
            const input='document.getElementById("filter")'
            if(single){
                await wait('document.querySelector("article")')
                for(const w of [360,390]){
                    await size(w)
                    assert(await evaluate('!'+toggle+' && !'+panel))
                    await snapshot('single-session',w)
                }
                return
            }
            await wait('document.getElementById("login")')
            await evaluate(`(()=>{
                const form=document.getElementById('login')
                form.elements.username.value='admin'
                form.elements.password.value=${JSON.stringify(password)}
                form.requestSubmit()
            })()`)
            const beacon='[...document.querySelectorAll("#sessions button")].find(b=>b.textContent==="Beacon")'
            await wait(beacon)
            await evaluate(beacon+'.click()')
            await wait('document.querySelector(".transcript-screen article")')
            for(const w of [360,390]){
                await size(w)
                await snapshot('reading',w)
                assert(await evaluate(toggle+'.offsetWidth>0 && !'+panel+'.offsetWidth'))
                const first=await evaluate(`(()=>{
                    const row=document.querySelector('.transcript-screen article')
                    const line=row.querySelector('p')
                    return {top:row.getBoundingClientRect().top,
                        visible:line.textContent==='Two bells.' && line.getBoundingClientRect().bottom<=innerHeight}
                })()`)
                console.log(browser,w,'first row',Math.round(first.top))
                assert(first.visible,'The first line of dialogue should fit on screen')
                await evaluate(toggle+'.focus()')
                await press(true)
                await wait('document.activeElement==='+input)
                assert.equal(await evaluate(toggle+'.getAttribute("aria-expanded")'),'true')
                assert.equal(await evaluate(beacon+'.getAttribute("aria-current")'),'true')
                // An empty field allows Escape to return to the disclosure.
                // A nonempty search delegates Escape to the native input.
                await evaluate(`(()=>{
                    const field=${input}
                    field.value=''
                    field.dispatchEvent(new Event('input',{bubbles:true}))
                })()`)
                await snapshot('sessions',w)
                await press(false)
                await wait('document.activeElement==='+toggle)
                assert.equal(await evaluate(toggle+'.getAttribute("aria-expanded")'),'false')
                await press(true)
                await wait('document.activeElement==='+input)
                await evaluate(`(()=>{
                    const field=${input}
                    field.value='Bea'
                    field.dispatchEvent(new Event('input',{bubbles:true}))
                    const result=${beacon}
                    result.focus()
                    result.click()
                })()`)
                await wait('!'+panel+'.offsetWidth')
                await wait('document.activeElement==='+toggle)
                assert.equal(await evaluate(input+'.value'),'Bea')
            }
            await size(1360)
            assert(await evaluate('!'+toggle+'.offsetWidth && '+panel+'.offsetWidth>0'))
        },options)
        // Keep credentials out of the standalone demo browser profile.
        await check(origin,false)
        await check(demo,true)
    }
})
