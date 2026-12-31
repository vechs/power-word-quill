// Phone-sized synthetic fixtures exercise real navigation and Find handlers.
// Run after building the hybrid server shell. No account or media is needed.
import assert from 'node:assert/strict'
import {mkdir,readFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const out='dist/review/compact'
await mkdir(out,{recursive:true})
const field='[data-knowledge-nav] input[type=search]'
async function check(url,host,locales=[]){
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
        if(name.startsWith('board')){
            const targets=await evaluate(`[...document.querySelectorAll(':is(.board-tools,.lane-header) button[data-compact]')]
                .filter(el=>el.offsetWidth).map(el=>[el.offsetWidth,el.offsetHeight])`)
            assert(targets.length>=2 && targets.every(([w,h])=>w>=44 && h>=44),id+' compact targets '+JSON.stringify(targets))
        }
    }
    if(!locales.length){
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
        return
    }
    const catalog=JSON.parse(await readFile(new URL('../../crates/quill_server/web/messages.json',import.meta.url)))
    await call('Emulation.setEmulatedMedia',{features:[{name:'forced-colors',value:'active'}]})
    for(const locale of locales){
        const labels=catalog[locale]
        const language=locale==='de'?'de-DE':locale
        await call('Emulation.setUserAgentOverride',{userAgent:await evaluate('navigator.userAgent'),acceptLanguage:language})
        for(const route of ['sessions','notebook','journal','graph','board']){
            await visit(url+'/'+route+'#pwq-demo')
            await wait(`document.querySelector('[data-section-tabs] h2') && document.querySelector('#pwq-loading')?.hidden`)
            assert(await evaluate(`matchMedia('(forced-colors:active)').matches && navigator.languages[0]===${JSON.stringify(language)}`))
            for(const width of [360,390]){
                assert.equal(await size(width),width)
                await fits(route+'-contrast'+(locale==='de'?'':'-'+locale))
                const read=selector=>evaluate(`[...document.querySelectorAll(${JSON.stringify(selector)})].map(n=>n.textContent.trim())`)
                assert(await evaluate(`(()=>{
                    const tabs=[...document.querySelectorAll('[data-section-tabs] > button[aria-pressed]')]
                    const actions=[...document.querySelectorAll('[data-section-tabs] > button:not([aria-pressed])')]
                    if(actions.some(b=>b.offsetTop<=tabs[0].offsetTop || b.offsetTop!==actions[0].offsetTop))return false
                    const label=document.createRange()
                    return tabs.length===3 && tabs.every(b=>{
                        label.selectNodeContents(b)
                        return b.offsetTop===tabs[0].offsetTop && label.getClientRects().length===1
                    })
                })()`),'Keep translated primary tabs on one line')
                assert((await read('header button')).includes(labels['Reset now']))
                assert(await evaluate(`(()=>{
                    const button=document.querySelector('[data-theme-cycle]')
                    return getComputedStyle(button,'::before').backgroundColor===getComputedStyle(button).color
                })()`),'The theme glyph should follow the high-contrast text colour')
                if(route==='sessions'){
                    assert(await evaluate(`(()=>{
                        const edit=document.querySelector('.line-edit')
                        const icon=getComputedStyle(edit,'::before')
                        return edit.title===${JSON.stringify(labels.Edit)} && edit.getAttribute('aria-label')===edit.title &&
                            getComputedStyle(edit).fontSize==='0px' && icon.display!=='none' &&
                            icon.maskImage!=='none' && edit.offsetHeight>=44
                    })()`),'Forced colours must keep Edit recognisable without splitting its name')
                }else if(route==='notebook'){
                    const badges=await read('.note-audience')
                    assert(badges.some(b=>b.includes(labels.Note) && b.includes(labels['Only me'])))
                    assert(badges.some(b=>b.includes(labels.Handout) && b.includes(labels['Campaign members'])))
                }else if(route==='journal'){
                    assert.deepEqual(await read('.journal-strip button'),[labels.Collections,labels.Sources,labels.Discussion])
                }else if(route==='graph'){
                    const chips=await read('button.neighbour .excerpt')
                    for(const [symbol,label] of [['↔','Both directions'],['←','Incoming'],['→','Outgoing']]){
                        assert(chips.includes(symbol+' '+labels[label]))
                    }
                }else{
                    assert.equal((await read('.board-tools select option'))[0],labels['Group by status'])
                }
            }
        }
    }
}
await serve(null,async url=>{
    await withBrowser(url,host=>check(url,host))
    await withFirefox(url,host=>check(url,host),{emulateViewport:true})
    // Bounded batches keep the existing per-profile watchdog in effect.
    const batches=process.argv.includes('--locales')?[['de','fr','es'],['en','ja','ko','zh-CN']]:[['de']]
    for(const batch of batches)await withBrowser(url,host=>check(url,host,batch))
})
