// A disposable, silent recording exercises actual same-origin media playback.
// No device permissions, real sessions or external application are required.
import assert from 'node:assert/strict'
import {seed} from './session-fixture.mjs'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password,['speaker','mixed'])
    for(const width of [1440,390])await withBrowser(origin,async host=>{
        const {call,click,evaluate,wait}=host
        await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:width<700})
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector("#pwq-reader form")
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await activate(host,'Sessions')
        await wait('document.querySelector(".audio-toggle")')
        assert.equal(await evaluate('document.querySelector(".audio-toggle").ariaLabel'),'Play mixed')
        const rect=cls=>evaluate(`(()=>{
            const r=document.querySelector("${cls}").getBoundingClientRect()
            return [r.left,r.width,r.y+r.height/2]
        })()`)
        const [left,w,y]=await rect('.audio-toggle')
        await click(left+w/2,y)
        await wait('document.querySelector(".audio-player [title=Restart]") && document.querySelector(".pwq-seek").value>0.5')
        await evaluate('window.originalSeek=document.querySelector(".pwq-seek");true')
        await wait('document.querySelector(".pwq-seek").value>1.4')
        assert(await evaluate('originalSeek===document.querySelector(".pwq-seek")'))
        assert.equal(await evaluate('document.querySelector(".audio-toggle").ariaLabel'),'Pause mixed')
        for(const cls of ['.pwq-seek','.audio-volume']){
            const [start,length,top]=await rect(cls)
            const drag=(type,at)=>call('Input.dispatchMouseEvent',{type,x:start+length*at,y:top,
                button:'left',buttons:type==='mouseReleased'?0:1,clickCount:1})
            await drag('mousePressed',0.8)
            await drag('mouseMoved',0.5)
            await delay(300)
            await drag('mouseMoved',0.25)
            await drag('mouseReleased',0.25)
            await delay(100)
            const ratio=await evaluate(`(()=>{const el=document.querySelector("${cls}");return el.value/el.max})()`)
            assert(ratio>0.1 && ratio<0.5,cls+' ratio '+ratio)
        }
        assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
        await host.visit(origin+'audio')
        await wait('document.querySelector(".selected-track strong")?.textContent==="mixed"')
        const other=".audio-track button[aria-label='Play speaker']"
        const [x,size,top]=await rect(other)
        await click(x+size/2,top)
        await wait('document.querySelector(".selected-track strong")?.textContent==="speaker"')
        await wait('document.querySelector(".audio-toggle")?.ariaLabel==="Pause speaker"')
        assert.equal(await evaluate('document.querySelector(".audio-track button").ariaLabel'),'Play mixed')
        const [play,w2,y2]=await rect('.audio-toggle')
        await click(play+w2/2,y2)
        await wait('document.querySelector(".audio-toggle")?.ariaLabel==="Play speaker"')
        assert.equal(await evaluate('document.querySelector(".selected-track strong").textContent'),'speaker')
    })
})
