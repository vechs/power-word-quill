// Exercise the published WASM controls in disposable demo profiles. Use
// pointer coordinates and keyboard events, never a direct model mutation.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,serve} from './portal-host.mjs'

const picker=label=>'document.querySelector(\'[data-pref-picker] [role=combobox][aria-label="'+label+'"]\')'
const current='document.querySelector("[role=listbox]:not([hidden]) [data-current]")'
async function exercise(host){
    const {evaluate,wait,call,click}=host
    const press=async key=>{
        if(!call)return host.key(({Enter:'\uE007',Escape:'\uE00C',ArrowDown:'\uE015',End:'\uE010',Tab:'\uE004',' ':'\uE00D'})[key]||key)
        for(const type of ['rawKeyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key})
    }
    async function hit(target,right=false){
        const [x,y]=await evaluate(`(()=>{
            const r=${target}.getBoundingClientRect()
            return [Math.floor(${right?'r.right-24':'r.left+r.width/2'}),Math.floor(r.top+r.height/2)]
        })()`)
        await click(x,y)
    }
    const avatar='document.querySelector("header button[data-avatar]")'
    await wait(avatar+'?.textContent && '+avatar+'.textContent!=="?" && document.querySelector("main")')
    await wait('document.querySelector("body.hybrid #pwq-reader, body > canvas")')
    const canvas=await evaluate('!!document.querySelector("body > canvas")')
    if(canvas)await evaluate('document.querySelector("body > canvas").setAttribute("data-test-attached","")')
    await press('p')
    await wait('document.querySelector("#pwq-reader [data-preferences]")')
    if(canvas)assert(await evaluate('document.querySelector("canvas[data-test-attached]").inert'))
    await activate(host,'General')
    const vision=picker('Colour vision')
    await wait(vision)
    await evaluate(vision+'.focus()')
    await press('Enter')
    await press('t')
    assert.equal(await evaluate(current+'.dataset.optionValue'),'tritanopia')
    await press('Escape')
    assert.equal(await evaluate(vision+'.value'),'')
    assert.equal(await evaluate(vision+'.getAttribute("aria-expanded")'),'false')
    await press('ArrowDown')
    await press('Enter')
    await wait(vision+'?.value==="deuteranopia"')
    assert.equal(await evaluate(vision+'===document.activeElement'),true)
    const submit=picker('Submit edits with')
    await evaluate(submit+'.focus()')
    await press(' ')
    await press('End')
    await press('Tab')
    assert.equal(await evaluate(submit+'.value'),'false')
    assert.equal(await evaluate(submit+'.getAttribute("aria-expanded")'),'false')
    if(call)await call('Emulation.setDeviceMetricsOverride',{width:375,height:520,deviceScaleFactor:1,mobile:true})
    const zoom=picker('Transcript text zoom')
    await evaluate(zoom+'.scrollIntoView({block:"end"})')
    if(call) {
        assert(await evaluate('[...document.querySelectorAll("[data-preferences] > [data-row] button,[data-pref-picker] [role=combobox]")].every(b=>b.getBoundingClientRect().height>=44)'))
        assert(await evaluate('document.querySelector("[data-preferences] > [data-row]").getBoundingClientRect().top>=0'))
    }
    await hit(zoom)
    const menu=zoom+'.nextElementSibling'
    await wait(menu+'?.hidden===false')
    assert.equal(await evaluate(`(()=>{const r=${menu}.getBoundingClientRect()
        return r.left>=0&&r.top>=0&&r.bottom<=innerHeight&&r.right<=innerWidth})()`),true)
    await press('End')
    // Avoid the browser's overlay scrollbar at the far edge.
    await hit(current,true)
    await wait(zoom+'?.value==="200"')
    await hit(zoom)
    await click(4,4)
    assert.equal(await evaluate(menu+'.hidden'),true)
    const checkbox='document.querySelector("[data-pref-fields] input[type=checkbox]")'
    const initial=await evaluate(checkbox+'.checked')
    await evaluate(checkbox+'.scrollIntoView({block:"center"})')
    await hit(checkbox)
    await wait(checkbox+'?.checked==='+!initial)
    await activate(host,'Cancel')
    await wait('!document.querySelector("[data-preferences]")')
    if(canvas)await wait('!document.querySelector("#pwq-reader") && document.querySelector("canvas[data-test-attached]")?.inert===false')
    if(call)await call('Emulation.setDeviceMetricsOverride',{width:1360,height:850,deviceScaleFactor:1,mobile:false})
    // Find should focus the real session search. P must then be typed as text.
    await press('f')
    await wait('document.activeElement.matches("[data-find] input, body > textarea")')
    if(canvas)await evaluate('new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))')
    if(call){
        await call('Input.dispatchKeyEvent',{type:'keyDown',key:'p',text:'p',code:'KeyP'})
        await call('Input.dispatchKeyEvent',{type:'keyUp',key:'p',code:'KeyP'})
    }else await press('p')
    await wait('document.querySelector("[data-find] input")?.value==="p"')
    assert.equal(await evaluate('!!document.querySelector("[data-preferences]")'),false)
}
const paths=process.env.PWQ_PORTAL_DIR?[process.env.PWQ_PORTAL_DIR]:['dist/hybrid','dist/portal']
for(const path of paths){
    process.env.PWQ_PORTAL_DIR=path
    await serve(null,async url=>{
        for(const browser of [withBrowser,withFirefox]){
            await browser(url+'#pwq-demo',exercise)
            console.log(path,browser.name,'preference control keyboard navigation and pointer selection passed')
        }
    })
}
