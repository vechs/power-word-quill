// Phone-sized synthetic fixtures exercise real navigation and Find handlers.
// Run after building the hybrid server shell. No account or media is needed.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const out='dist/review/compact'
await mkdir(out,{recursive:true})
const field='[data-knowledge-nav] input[type=search]'
async function check(url,host){
    const {evaluate,wait,call,key,visit,capture,resize}=host
    const engine=call?'chrome':'firefox'
    const size=async width=>{
        if(call)await call('Emulation.setDeviceMetricsOverride',{width,height:844,mobile:true,deviceScaleFactor:1.25})
        else await resize(width,844,1.25)
        await delay(200)
        return evaluate('innerWidth')
    }
    const fits=async(name)=>{
        await evaluate('document.fonts.ready.then(()=>true)')
        await delay(160)
        const width=await evaluate('innerWidth')
        const id=engine+'-'+name+'-'+width
        await capture(out+'/'+id+'.png')
        const issue=await evaluate(`(()=>{
            const root=document.querySelector('#pwq-reader')
            return [document.documentElement,root,...root.querySelectorAll('main,.board-tools,.board-tools select,[data-knowledge-nav],[data-section-tabs],button[aria-pressed=true],button.neighbour .excerpt')].filter(el=>{
                const rect=el.getBoundingClientRect()
                return el.clientWidth && (el.scrollWidth>el.clientWidth+1 || rect.right>innerWidth+1 || rect.left< -1)
            }).map(el=>[el.tagName,el.className,el.clientWidth,el.scrollWidth])
        })()`)
        console.log(id)
        assert.deepEqual(issue,[],id)
    }
    const press=async()=>{
        if(key)return key('\uE007')
        for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key:'Enter',code:'Enter',windowsVirtualKeyCode:13,text:type==='keyDown'?'\r':''})
    }
    for(const route of ['journal','graph']){
        const content=route==='journal'?'.journal-title':'button.neighbour'
        await visit(url+'/'+route+'#pwq-demo')
        await wait(`document.querySelector('${content}')`)
        for(const w of [360,390]){
            assert.equal(await size(w),w)
            await fits(route)
            await evaluate(`(()=>{
                const input=document.querySelector('${field}')
                input.focus()
                input.value='no such lighthouse'
                input.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            const clear=`[...document.querySelectorAll('button')].find(b=>b.textContent==='Clear filters')`
            await wait(clear+'!=null')
            await evaluate(clear+'.focus()')
            await fits(route+'-filtered')
            await press()
            await wait(`document.querySelector('${content}')`)
            assert(await evaluate(`document.activeElement.matches('${field}') && document.activeElement.value===''`))
        }
    }
    await visit(url+'/board#pwq-demo')
    await wait("document.querySelectorAll('.lane').length===3")
    await evaluate(`(()=>{
        const lane=document.querySelector('.board-tools select:last-child')
        lane.value='Open questions'
        lane.dispatchEvent(new Event('change',{bubbles:true}))
    })()`)
    await wait("document.querySelectorAll('.lane').length===1")
    for(const w of [360,390]){
        assert.equal(await size(w),w)
        await fits('board-filtered')
        // Native selects hide clipped text from scrollWidth, so measure the
        // chosen label in the same font and leave room for the dropdown arrow.
        const room=await evaluate(`[...document.querySelectorAll('.board-tools select')].map(el=>{
            const span=document.createElement('span')
            span.style.cssText='position:absolute;white-space:nowrap'
            const style=getComputedStyle(el)
            span.style.font=style.fontWeight+' '+style.fontSize+' '+style.fontFamily
            span.textContent=el.selectedOptions[0].textContent
            el.after(span)
            const width=span.getBoundingClientRect().width
            span.remove()
            return el.clientWidth-width
        })`)
        assert.equal(room.length,2)
        assert(room.every(px=>px>=30),engine+' board needs more room for selected filters at '+w+': '+room)
    }
    if(!call)return
    await call('Emulation.setUserAgentOverride',{userAgent:await evaluate('navigator.userAgent'),acceptLanguage:'de-DE,de'})
    await call('Emulation.setEmulatedMedia',{features:[{name:'forced-colors',value:'active'}]})
    for(const route of ['sessions','notebook','journal','graph']){
        await visit(url+'/'+route+'#pwq-demo')
        await wait(`document.querySelector('[data-section-tabs] h2') && document.querySelector('#pwq-loading')?.hidden`)
        assert(await evaluate(`matchMedia('(forced-colors:active)').matches && navigator.languages[0]==='de-DE'`))
        for(const width of [360,390]){
            assert.equal(await size(width),width)
            await fits(route+'-contrast')
        }
    }
}
await serve(null,async url=>{
    await withBrowser(url,host=>check(url,host))
    await withFirefox(url,host=>check(url,host),{emulateViewport:true})
})
