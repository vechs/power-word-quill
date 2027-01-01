// A disposable, muted synthetic recording exercises actual same-origin media playback.
// No device permissions, real sessions or external application are required.
import assert from 'node:assert/strict'
import {seed} from './session-fixture.mjs'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password,['speaker','mixed'],undefined,{pulses:true,seconds:90})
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
        await wait('document.querySelectorAll(".audio-overview svg path").length===3')
        assert.equal(await evaluate('[...document.querySelectorAll(".audio-overview path")].filter(p=>getComputedStyle(p).display!=="none").length'),1)
        assert.equal(await evaluate('document.querySelector(".audio-state")?.textContent'),'Ready')
        const rect=cls=>evaluate(`(()=>{
            const r=document.querySelector("${cls}").getBoundingClientRect()
            return [r.left,r.width,r.y+r.height/2]
        })()`)
        const press=async selector=>{
            const [left,width,y]=await rect(selector)
            await click(left+width/2,y)
        }
        const toggle=async expanded=>{
            await press('.audio-details')
            await wait(`document.querySelector(".audio-details")?.ariaExpanded==="${expanded}"`)
            assert(await evaluate('document.activeElement.matches(".audio-details")'))
        }
        const phone=width<700
        assert.equal(await evaluate('document.querySelector(".audio-details").ariaExpanded'),String(!phone))
        assert.equal(await evaluate('!!document.querySelector(".audio-settings")'),!phone)
        assert.equal(await evaluate('document.querySelector(".audio-details").ariaLabel'),phone?'Expand player':'Collapse player')
        assert(await evaluate(`document.querySelector(".audio-overview path").getAttribute("d").includes("V264") &&
            /V4[0-9][0-9]/.test(document.querySelector(".audio-overview path").getAttribute("d"))`))
        await evaluate(`(()=>{
            const play=HTMLMediaElement.prototype.play
            HTMLMediaElement.prototype.play=function(){this.muted=true;return play.call(this)}
        })()`)
        const [left,w,y]=await rect('.audio-toggle')
        await click(left+w/2,y)
        if(phone)await toggle(true)
        await wait('document.querySelector(".audio-player [title=Restart]") && document.querySelector(".pwq-seek").value>0.5')
        const position=()=>evaluate('parseFloat(document.querySelector(".audio-playhead").style.left)')
        const initial=await position()
        await evaluate('window.originalSeek=document.querySelector(".pwq-seek");true')
        await wait('document.querySelector(".pwq-seek").value>1.4')
        assert(await evaluate('originalSeek===document.querySelector(".pwq-seek")'))
        await wait(`parseFloat(document.querySelector(".audio-playhead").style.left)>${initial}`)
        assert.equal(await evaluate('document.querySelector(".audio-toggle").ariaLabel'),'Pause mixed')
        if(phone){
            await wait('document.querySelector(".windowed .wave-strip svg path")')
            assert(await evaluate(`(()=>{
                const w=document.querySelector(".windowed")
                return w.scrollWidth>=w.clientWidth*2.9 && w.tabIndex===0 &&
                    w.querySelector("path").getAttribute("d").includes("V131")
            })()`))
            const [x,size,mid]=await rect('.windowed')
            await call('Emulation.setTouchEmulationEnabled',{enabled:true})
            const touch=(type,p)=>call('Input.dispatchTouchEvent',{type,
                touchPoints:p?[{x:x+size*p,y:mid}]:[]})
            await touch('touchStart',.82)
            for(const p of [.63,.42,.18]){
                await touch('touchMove',p)
                await delay(70)
            }
            await delay(160)
            await touch('touchEnd')
            await call('Emulation.setTouchEmulationEnabled',{enabled:false})
            await wait('document.querySelector(".windowed").scrollLeft>40')
            assert(await evaluate('document.querySelector(".pwq-seek").value<15'))
            await click(x+size*.6,mid)
            await wait('document.querySelector(".pwq-seek").value>20')
        }else assert(await evaluate('!document.querySelector(".windowed")'))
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
        assert.deepEqual(await evaluate('[...document.querySelectorAll(".mark-in,.mark-out")].map(b=>[b.ariaLabel,b.disabled,b.hasAttribute("data-glyph")])'),
            [['Set selection start',false,true],['Set selection end',true,true]])
        await host.capture('dist/markers-'+width+'.png')
        await press('.mark-in')
        await wait('!document.querySelector(".mark-out").disabled')
        await delay(850)
        await press('.mark-out')
        await wait('document.querySelector(".play-range")')
        await press('.play-range')
        await wait('document.querySelector(".audio-toggle")?.ariaLabel==="Play mixed"')
        assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
        await host.capture('dist/selection-'+width+'.png')
        const marks='[...document.querySelectorAll(".mark-in,.mark-out")].map(b=>b.textContent)'
        const before=await evaluate(marks)
        assert.deepEqual(await evaluate('[...document.querySelectorAll(".mark-in,.mark-out")].map(b=>b.ariaLabel)'),
            ['Set selection start · '+before[0],'Set selection end · '+before[1]])
        await press('.trim-selection')
        await wait('document.querySelector(".trim-edges button")')
        await press('.trim-edges button:nth-child(2)')
        await wait('document.querySelector(".mark-in").textContent!=='+JSON.stringify(before[0]))
        assert.equal((await evaluate(marks))[1],before[1])
        assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
        await host.capture('dist/trim-'+width+'.png')
        await press('.trim-selection')
        await wait('!document.querySelector(".trim-edges")')
        const selection=await evaluate(marks)
        const fullHeight=await evaluate('document.querySelector(".audio-player").offsetHeight')
        await toggle(false)
        assert(await evaluate(`!document.querySelector(".audio-settings,.audio-range") &&
            !!document.querySelector(".audio-player .audio-speed") &&
            !!document.querySelector(".audio-player .pwq-seek") &&
            !!document.querySelector(".audio-overview svg") &&
            parseFloat(document.querySelector(".audio-marked").style.width)>0 &&
            document.querySelector(".audio-player").offsetHeight<${fullHeight} &&
            document.documentElement.scrollWidth<=innerWidth`))
        await host.capture('dist/compact-player-'+width+'.png')
        await toggle(true)
        assert.deepEqual(await evaluate(marks),selection)
        await press('.clear-range')
        await wait('!document.querySelector(".play-range,.audio-marked")')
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
