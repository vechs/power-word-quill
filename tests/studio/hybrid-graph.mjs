// Exercise the hybrid graph against synthetic, disposable server data. Both
// renderers must follow the same controller binding for each visible button.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR ??= 'dist/hybrid'
const ready='document.body.matches(".hybrid.graph-ready")'
const canvas='document.querySelector("body > canvas")'
const graph='document.querySelector("#pwq-reader .constellation")'
const title='document.querySelector("#pwq-reader .graph-inspector h2")?.textContent'
const downloads='performance.getEntriesByType("resource").filter(r=>new URL(r.name).pathname.endsWith("/quill_graph_bg.wasm")).length'
const frames='new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true))))'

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

async function check(host){
    const {evaluate,wait,click}=host
    await wait('document.querySelectorAll("#pwq-reader article").length===12')
    await activate(host,'Knowledge')
    await activate(host,'Board')
    await wait('document.querySelector("#pwq-reader .lanes")')
    assert.equal(await evaluate(downloads),0,'GPUI must stay cold until needed')
    assert(await evaluate(canvas+'===null'))
    await activate(host,'Graph')
    await wait(ready)
    assert.equal(await evaluate(downloads),1)
    assert.equal(await evaluate(graph+'.querySelectorAll("button").length'),9)
    assert.equal(await evaluate(title),'The Hollow Beacon')
    await evaluate('window.firstGraph='+canvas+',true')

    // GPUI puts the first of eight neighbours in the upper left column.
    // Click the actual GPU surface, not the HTML fallback beneath it.
    const [x,y]=await evaluate(`(()=>{
        const rect=window.firstGraph.getBoundingClientRect()
        return [Math.round(rect.x+rect.width*0.17),Math.round(rect.y+rect.height*0.2)]
    })()`)
    assert(await evaluate(`document.elementFromPoint(${x},${y})===window.firstGraph`))
    await click(x,y)
    await wait(title+'==="Glass Harbour"')
    await activate(host,'Back')
    await wait(ready+' && '+title+'==="The Hollow Beacon"')
    await keyboardNeighbour(host)

    // Leave while a newly selected frame may still be pending. Neither the
    // old draw nor a previous button handle may resurrect the graph.
    await activate(host,'Board')
    await wait('document.querySelector("#pwq-reader .lanes")')
    await evaluate(frames)
    assert.equal(await evaluate(ready),false)
    assert.equal(await evaluate(graph+'===null'),true)
    assert(await evaluate(`document.elementFromPoint(${x},${y})!==window.firstGraph`))
    await activate(host,'Graph')
    await wait(ready)
    assert(await evaluate(canvas+'===window.firstGraph'))
    assert.equal(await evaluate(downloads),1)
    assert.equal(await evaluate('document.activeElement.matches("body > textarea")'),false)
}

await serve(null,async url=>{
    for(const [name,browser] of [['Chrome',withBrowser],['Firefox',withFirefox]]){
        await browser(url+'#pwq-demo',check)
        console.log(name,'lazy graph, GPU selection, native keyboard and warm revisit passed')
    }
    await withBrowser(url+'#pwq-demo',async host=>{
        await host.wait('document.querySelectorAll("#pwq-reader article").length===12')
        // Delay only the graph binary in this disposable browser. Leave the
        // graph after import but before the wasm-bindgen module is initialised.
        await host.evaluate(`(()=>{
            const fetchAsset=window.fetch
            window.fetch=(path,options)=>String(path).endsWith('/quill_graph_bg.wasm')
                ?new Promise(resolve=>window.resumeGraph=()=>resolve(fetchAsset(path,options)))
                :fetchAsset(path,options)
        })()`)
        await activate(host,'Knowledge')
        await activate(host,'Graph')
        await host.wait('!!window.resumeGraph')
        await activate(host,'Board')
        await host.evaluate('window.resumeGraph()')
        await host.wait(downloads+'===1')
        await host.evaluate(frames)
        assert.equal(await host.evaluate(ready),false)
        await activate(host,'Graph')
        await host.wait(ready)
        assert.equal(await host.evaluate(downloads),1)
        console.log('Navigation during compilation does not discard the next graph')
    })
    await withBrowser(url+'#pwq-demo',async host=>{
        await host.call('Network.enable')
        await host.call('Network.setBlockedURLs',{urls:['*quill_graph_bg.wasm*']})
        await activate(host,'Knowledge')
        await activate(host,'Graph')
        await host.wait('document.body.matches(".hybrid.graph-fallback")')
        assert.equal(await host.evaluate(ready),false)
        await keyboardNeighbour(host)
        await activate(host,'Transcript')
        await host.wait('document.querySelectorAll("#pwq-reader article").length===12')
        console.log('Chrome blocked graph module, DOM fallback and navigation passed')
    })
})
