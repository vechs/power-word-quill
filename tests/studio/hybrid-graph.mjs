// Exercise the hybrid graph against synthetic, disposable server data.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR ??= 'dist/hybrid'
const graph='document.querySelector("#pwq-reader .constellation")'
const title='document.querySelector("#pwq-reader .graph-inspector h2")?.textContent'
const runtimes='performance.getEntriesByType("resource").filter(r=>new URL(r.name).pathname.endsWith(".wasm")).length'

async function keyboardNeighbour({evaluate,wait,key,call}){
    const target=graph+'.querySelectorAll("button")[1]'
    const before=await evaluate(title)
    await evaluate(target+'.focus()')
    assert(await evaluate('document.activeElement==='+target))
    if(key)await key('\uE007')
    else for(const type of ['keyDown','keyUp']){
        await call('Input.dispatchKeyEvent',{type,key:'Enter',code:'Enter',windowsVirtualKeyCode:13,
            text:type==='keyDown'?'\r':''})
    }
    await wait(title+' && '+title+'!=='+JSON.stringify(before))
}

async function layeredRoute(host){
    const {evaluate,wait}=host
    const scene='JSON.parse('+graph+'.dataset.geometry)'
    const destination=`document.querySelector('select[aria-label="Path destination"]')`
    const steps='[...document.querySelectorAll(".graph-stage > [data-row]:last-child button")]'
    // The handout is linked to the quest, not the beacon. It only appears
    // when the graph traverses the second hop, including an incoming edge.
    const chart='The harbour chart'
    assert.equal(await evaluate(graph+'.textContent.includes("The harbour chart")'),false)
    await activate(host,'Layers')
    await wait(scene+'.layered && '+graph+'.textContent.includes("The harbour chart")')
    assert.equal(await evaluate(scene+'.positions.length'),await evaluate(graph+'.querySelectorAll("button").length'))
    await activate(host,'Find path')
    await wait(destination)
    await evaluate(`(()=>{
        const el=${destination}
        el.value=[...el.options].find(o=>o.textContent===${JSON.stringify(chart)}).value
        el.dispatchEvent(new Event("change",{bubbles:true}))
    })()`)
    await wait(steps+'.length===3')
    assert.deepEqual(await evaluate(steps+'.map(el=>el.textContent)'),['The Hollow Beacon','The missing ferry',chart])
    await evaluate(steps+'[1].click()')
    await wait(title+'==="The missing ferry"')
    await activate(host,'Back')
    await wait(title+'==="The Hollow Beacon" && '+scene+'.layered')
    await activate(host,'Layers')
    await wait('!'+scene+'.layered')
}

const svgReady='document.body.classList.contains("graph-svg-ready")'
const svgScene='JSON.parse('+graph+'.dataset.geometry)'
// Use actual card bounding boxes so CSS drift cannot move them away
// from the shared connector endpoints without failing the browser suite.
function registered(){
    const viewport=document.querySelector('.graph-scene')
    const rect=viewport.getBoundingClientRect()
    const {positions}=JSON.parse(viewport.parentElement.dataset.geometry)
    const cards=[...viewport.querySelectorAll('button[data-tile]')]
    const close=(a,b)=>Math.abs(a-b)<1
    const svg=viewport.querySelector('svg').viewBox.baseVal
    return close(rect.width,svg.width)&&close(rect.height,svg.height)&&
        cards.length===positions.length&&cards.every((card,i)=>{
            const r=card.getBoundingClientRect(),p=positions[i]
            return close(r.height,p.height)&&close(r.width,rect.width*p.width)&&
                close(r.x+r.width/2,rect.x+rect.width*p.x)&&close(r.y+r.height/2,rect.y+rect.height*p.y)
        })
}

async function checkSvg(host){
    const {evaluate,wait,click,call}=host
    await wait('document.querySelectorAll("#pwq-reader article").length===12')
    await activate(host,'Knowledge')
    await activate(host,'Graph')
    await wait(svgReady)
    const buttons=graph+'.querySelectorAll("button[data-tile]")'
    const checkGeometry=async()=>assert(await evaluate('('+registered+')()'),'Card and connector coordinates must agree')
    const noGpu=async()=>{
        assert.equal(await evaluate(runtimes),1)
        assert(await evaluate('!document.querySelector("canvas")'))
    }
    await noGpu()
    await checkGeometry()
    assert.equal(await evaluate(buttons+'.length'),9)
    assert.equal(await evaluate(graph+'.querySelectorAll("path.arrow").length'),await evaluate(svgScene+'.edges.length'))
    assert(await evaluate(graph+'.querySelector("svg").getAttribute("aria-hidden")==="true"'))
    const [x,y]=await evaluate(`(()=>{
        const box=[...${buttons}].find(button=>button.textContent.includes('Mira Vale')).getBoundingClientRect()
        return [Math.round(box.left+box.width/2),Math.round(box.top+box.height/2)]
    })()`)
    await click(x,y)
    await wait(title+'==="Mira Vale"')
    await activate(host,'Back')
    await wait(title+'==="The Hollow Beacon" && '+svgReady)
    await activate(host,'Fit diagram')
    await wait(graph+'.querySelector(".graph-scene.compact")')
    await checkGeometry()
    await activate(host,'Fit diagram')
    await wait(svgReady+' && !'+svgScene+'.compact')
    await layeredRoute(host)
    await activate(host,'Layers')
    await wait(svgReady+' && '+svgScene+'.layered')
    const initial=await evaluate(svgScene+'.width')
    await evaluate('document.querySelector(\'button[aria-label="Zoom in"]\').click()')
    await wait(svgReady+' && '+svgScene+'.width>'+initial)
    await checkGeometry()
    await evaluate(graph+'.dispatchEvent(new KeyboardEvent("keydown",{key:"ArrowDown",bubbles:true}))')
    await wait(graph+'.scrollTop>0')
    await evaluate(graph+'.dispatchEvent(new KeyboardEvent("keydown",{key:"Home",bubbles:true}))')
    await wait(graph+'.scrollTop===0')
    if(call){
        const {x,y}=await evaluate(`(()=>{const r=${graph}.getBoundingClientRect();return {x:r.left+30,y:r.top+350}})()`)
        for(const [type,dy] of [['mousePressed',0],['mouseMoved',-90],['mouseReleased',-90]])
            await call('Input.dispatchMouseEvent',{type,x,y:y+dy,button:'left',buttons:type==='mouseReleased'?0:1,clickCount:1})
        await wait(graph+'.scrollTop>0')
    }
    await activate(host,'Layers')
    await wait(svgReady+' && !'+svgScene+'.layered')
    // Check automatic fallback before opting into a persistent diagram.
    const resize=width=>call('Emulation.setDeviceMetricsOverride',{width,height:850,deviceScaleFactor:1,mobile:false})
    if(call){
        await resize(390)
        await wait('!'+svgReady)
        assert.equal(await evaluate(buttons+'.length'),9)
        assert(await evaluate('document.querySelector("#pwq-reader").scrollWidth<=innerWidth+1'))
        assert.equal(await evaluate('document.querySelector(".graph-inspector").offsetHeight'),0)
        await activate(host,'Details')
        await wait('document.querySelector(".graph-inspector").offsetHeight > 0')
        await activate(host,'Hide details')
        await resize(1360)
        await wait(svgReady)
    }
    await activate(host,'List')
    await wait('document.querySelector(".graph-list .hub .excerpt")')
    assert.equal(await evaluate('document.querySelectorAll(".graph-list .neighbour").length'),8)
    await activate(host,'Diagram')
    await wait(svgReady)
    if(call){
        // Explicit Diagram keeps the pannable surface when narrowing again.
        await resize(390)
        await wait('innerWidth===390 && document.querySelector(".exploring.mapped .graph-paths path.arrow")')
        assert(await evaluate(graph+'.scrollWidth>innerWidth && document.querySelector("#pwq-reader").scrollWidth<=innerWidth+1'))
        await resize(1360)
        await wait('innerWidth===1360 && '+svgReady)
    }
    await checkGeometry()
    await keyboardNeighbour(host)
    await activate(host,'Board')
    await wait('document.querySelector("#pwq-reader .lanes")')
    assert(await evaluate('!'+svgReady+' && !document.querySelector(".graph-paths")'))
    await activate(host,'Graph')
    await wait(svgReady)
    await noGpu()
    await checkGeometry()
}

await serve(null,async url=>{
    for(const [name,browser] of [['Chrome',withBrowser],['Firefox',withFirefox]]){
        await browser(url+'#pwq-demo',checkSvg)
        console.log(name,'SVG routes, zoom, keyboard, navigation and zero GPU downloads passed')
    }
    // Blocking the lazy SVG module must leave the authorised controls usable.
    await withBrowser(url+'#pwq-demo',async host=>{
        await host.call('Network.enable')
        await host.call('Network.setBlockedURLs',{urls:['*graph-svg.js*']})
        await host.wait('document.querySelectorAll("#pwq-reader article").length===12')
        await activate(host,'Knowledge')
        await activate(host,'Graph')
        await host.wait('document.body.matches(".hybrid.graph-fallback")')
        assert.equal(await host.evaluate(runtimes),1)
        await keyboardNeighbour(host)
        await activate(host,'Sessions')
        await host.wait('document.querySelectorAll("#pwq-reader article").length===12')
        console.log('Blocked SVG module leaves keyboard navigation usable without GPUI')
    })
})
