// Run directly with Node. Uses isolated Chrome and Firefox profiles and
// geckodriver on PATH. No release assets, GPU flags or real accounts.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {mkdir,readFile} from 'node:fs/promises'
import {createServer} from 'node:http'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'

const out='dist/html-canvas'
await mkdir(out,{recursive:true})
const page=await readFile(new URL('./html-canvas.html',import.meta.url))
const host=createServer((req,res)=>{
    if(!['/','/?fallback'].includes(req.url))return res.writeHead(404).end()
    res.writeHead(200,{'content-type':'text/html; charset=utf-8','cache-control':'no-store'}).end(page)
})
host.listen(0,'127.0.0.1')
await once(host,'listening')
const url='http://127.0.0.1:'+host.address().port+'/'
async function check({evaluate,accessible,call,key:webdriverKey,wait,click,capture},name,native){
    await wait('document.body.dataset.mode')
    const mode=await evaluate('document.body.dataset.mode')
    const browser=await evaluate('navigator.userAgent')
    console.log(name,mode,browser)
    const supports=await evaluate(`typeof CanvasRenderingContext2D.prototype.drawElementImage==='function'
        && typeof HTMLCanvasElement.prototype.requestPaint==='function'`)
    assert.equal(mode,(native??supports)?'HTML-in-Canvas':'HTML')
    const rendered=mode==='HTML-in-Canvas'
    assert.equal(await evaluate('document.querySelectorAll("section").length'),1)
    assert.equal(await evaluate('document.querySelectorAll("canvas section").length'),rendered?1:0)
    const gold=index=>`(()=>{
        const canvas=document.querySelector("canvas")
        const rect=canvas.getBoundingClientRect(),b=document.querySelectorAll("button")[${index}].getBoundingClientRect()
        const x=(b.left-rect.left+10)*devicePixelRatio,y=(b.top-rect.top+10)*devicePixelRatio
        return [...canvas.getContext("2d").getImageData(x,y,1,1).data].join(',')==="255,214,107,255"
    })()`
    if(rendered)await wait(gold(0))
    const [x,y]=await evaluate(`(()=>{
        const b=document.querySelectorAll('button')[1].getBoundingClientRect()
        return [Math.round(b.left+b.width/2),Math.round(b.top+b.height/2)]
    })()`)
    await click(x,y)
    await wait('document.querySelector("output").textContent.includes("bell")')
    if(rendered)await wait(gold(1)+' && !'+gold(0))
    if(call || webdriverKey){
        const key=async(key,code,windowsVirtualKeyCode)=>{
            if(webdriverKey)return webdriverKey(key==='Tab'?'\uE004':'\uE007')
            for(const type of ['keyDown','keyUp'])
                await call('Input.dispatchKeyEvent',{type,key,code,windowsVirtualKeyCode,
                    text:type==='keyDown'&&key==='Enter'?'\r':''})
        }
        await key('Tab','Tab',9)
        await wait('document.activeElement===document.querySelectorAll("button")[2]')
        await key('Enter','Enter',13)
        await wait('document.querySelector("output").textContent.includes("brass")')
        if(rendered)await wait(gold(2)+' && !'+gold(1))
        assert.equal(await evaluate('document.activeElement.getAttribute("aria-pressed")'),'true')
        console.log(name,'pointer, Tab, Enter and selected state passed')
    }
    if(accessible){
        const button=await accessible('section button')
        assert.equal(button.role,'button')
        assert(button.name.includes('Mira Vale'))
        assert.deepEqual(await accessible('h2'),{role:'heading',name:'Knowledge graph'})
        console.log(name,'computed role and name passed')
    }
    if(call){
        const {nodes}=await call('Accessibility.getFullAXTree')
        const roles=role=>nodes.filter(n=>!n.ignored&&n.role.value===role)
        const actions=roles('button')
        assert.equal(actions.length,3)
        for(const [index,title] of ['Mira Vale','The Hollow Beacon','The tide key'].entries()){
            assert(actions[index].name.value.includes(title))
            const prop=key=>actions[index].properties.find(p=>p.name===key)?.value.value
            assert.equal(String(prop('pressed')),String(index===2))
            if(index===2)assert.equal(prop('focused'),true)
        }
        assert(roles('heading').some(n=>n.name.value==='Knowledge graph'))
        console.log(name,'pointer, Tab, Enter and Chrome accessibility checks passed')
    }
    await capture(out+'/'+name+'.png')
}
try{
    await withBrowser(url,b=>check(b,'chrome',true))
    await withBrowser(url,b=>check(b,'chrome-hidpi',true),2)
    await withBrowser(url+'?fallback',b=>check(b,'chrome-fallback',false))
    await withFirefox(url,b=>check(b,'firefox'))
}finally{host.close()}
