// Exercise real focus, pointer input and history in the compiled portal.
// Only synthetic, disposable demo profiles. No browser flags enable the API.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {clickNavigation,serve} from './portal-host.mjs'

const mode='document.querySelector("#pwq-navigation")?.dataset.mode'
const active='document.querySelector("#pwq-navigation [data-section-tabs] [aria-pressed=true]")?.textContent'
const button='#pwq-navigation [data-section-tabs] button'
async function check(host,name){
    const {evaluate,wait,call,key,capture}=host
    await wait(active+'==="Sessions"')
    const available=await evaluate("typeof CanvasRenderingContext2D.prototype.drawElementImage==='function' && typeof HTMLCanvasElement.prototype.requestPaint==='function'")
    if(available)await wait(mode+'==="canvas"')
    else assert.equal(await evaluate(mode),'html')
    await evaluate("window.portalGPU=document.querySelector('body > canvas'),window.portalNav=document.querySelector('#pwq-navigation canvas'),true")
    await clickNavigation(host,'Sessions')
    await wait("document.activeElement.textContent==='Sessions'")
    const press=async(k,v,legacy)=>{
        if(key)return key(v)
        for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key:k,code:k,windowsVirtualKeyCode:legacy,
            text:type==='keyDown'&&k==='Enter'?'\r':''})
    }
    for(const [code,char,legacy,label] of [
        ['ArrowLeft','\uE012',37,'Knowledge'],['ArrowRight','\uE014',39,'Sessions'],
        ['End','\uE010',35,'Knowledge'],['Home','\uE011',36,'Sessions']
    ]){
        await press(code,char,legacy)
        assert.equal(await evaluate('document.activeElement.textContent'),label)
        assert.equal(await evaluate(active),'Sessions')
    }
    await press('Tab','\uE004',9)
    await wait("document.activeElement.textContent==='Notebook'")
    await press('Enter','\uE007',13)
    await wait(active+'==="Notebook"')
    assert.equal(await evaluate('document.activeElement.textContent'),'Notebook')
    assert.equal(await evaluate("window.portalNav===document.querySelector('#pwq-navigation canvas')"),true)
    if(host.accessible)assert.deepEqual(await host.accessible(button),{role:'button',name:'Sessions'})

    await clickNavigation(host,'New note')
    await wait('document.querySelector("canvas [role=dialog]")')
    await evaluate('window.traversals=0,addEventListener("popstate",()=>window.traversals++),history.back()')
    await wait('window.traversals===2 && history.state.route==="notebook"')
    assert(await evaluate('!!document.querySelector("canvas [role=dialog]")'))
    await press('Escape','\uE00C',27)
    await wait(active+'==="Notebook"')
    await evaluate('history.back()')
    await wait(active+'==="Sessions"')
    await clickNavigation(host,'Knowledge')
    await clickNavigation(host,'Graph')
    await wait('document.querySelector(\'canvas select[aria-label="Centre graph on entry"]\')')
    await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
    assert(await evaluate("window.portalGPU===document.querySelector('body > canvas')"))
    assert.equal(await evaluate("performance.getEntriesByName('pwq-wasm-ready').length"),1)
    await capture('dist/review/navigation-'+name+'.png')
    if(available){
        await wait(mode+'==="canvas"')
        await evaluate("document.querySelector('#pwq-navigation canvas').dispatchEvent(new Event('contextlost'))")
        await wait(mode+'==="html"')
        await clickNavigation(host,'Notebook')
        await wait(active+'==="Notebook"')
    }
    console.log(name,available?'drawable and recovery':'native HTML','pointer, keyboard, modal history and graph passed')
}
await mkdir('dist/review',{recursive:true})
await serve(null,async url=>{
    for(const [browser,name] of [[withBrowser,'chrome'],[withFirefox,'firefox']]){
        await browser(url+'#pwq-demo',host=>check(host,name))
    }
})
