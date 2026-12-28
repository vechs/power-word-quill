// Compare the shipping DOM tour and the GPUI preview, on the same synthetic campaign.
// No browser extensions, credentials, production endpoints or campaign directories.
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import {mkdir} from 'node:fs/promises'
import {serve} from './serve.mjs'
import {withBrowser} from './browser.mjs'

const runs = Number(process.argv[2] || 5)
assert(Number.isInteger(runs) && runs>0 && runs<=50)
const tabX={Journal:156, Board:246, Graph:321, Timeline:405, Transfer:500}
const variant = process.argv[3] || 'studio'
assert(['studio','studio-small','studio-oz'].includes(variant))
const out='dist/'+variant+'-checks'
await mkdir(out,{recursive:true})

async function measure(url,wasm,smoke){
    return withBrowser(url,async({click,call,wait,capture,evaluate})=>{
        // Fixed viewport and Original Gold. Real pointer input in both clients.
        const state='document.body.dataset'
        const tab = name => wasm ? state+'.tab === '+JSON.stringify(name)
            : `document.querySelector('.section-tabs [aria-pressed=true]')?.textContent === '${name}'`
        const settled = condition => evaluate(`new Promise((resolve,reject)=>{
            const start=performance.now()
            function check(){
                if(${condition})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
                else if(performance.now()-start>8000)reject(Error('No frame for requested tab'))
                else requestAnimationFrame(check)
            }
            check()
        })`)
        const first = await settled(wasm?tab('Journal'):tab('Transcript'))
        async function go(name){
            const [x,y]=wasm?[tabX[name],81]:await evaluate(`(()=>{
                const rect=[...document.querySelectorAll('.section-tabs button')].find(b=>b.textContent==='${name}').getBoundingClientRect()
                return [rect.x+rect.width/2,rect.y+rect.height/2]
            })()`)
            const start = await evaluate('performance.now()')
            await click(x,y)
            const end=await settled(tab(name))
            return {end,duration:end-start}
        }
        const graph=await go('Graph')
        const links = await evaluate(wasm?'Number('+state+'.neighbours)':"document.querySelectorAll('.neighbour').length")
        assert.equal(links,8)
        const bytes = await evaluate(`performance.getEntriesByType('navigation').concat(performance.getEntriesByType('resource'))
            .reduce((n,r)=>n+r.encodedBodySize,0)`)
        const firstLinear=wasm?await evaluate('Number('+state+'.linear)'):0
        const warm=[]
        for(let i=0;i<3;i++){
            for(const name of ['Board','Timeline','Graph'])warm.push((await go(name)).duration)
        }
        const result={firstMs:first,graphMs:graph.end,switchMs:median(warm),bytes,links}
        if(wasm){
            result.firstLinear=firstLinear
            result.lastLinear=await evaluate('Number('+state+'.linear)')
            assert(result.firstLinear>0 && result.lastLinear>=firstLinear)
        }
        // V8 heap is separate from the renderer, GPU and WASM address space.
        await call('HeapProfiler.collectGarbage')
        result.jsUsed=(await call('Runtime.getHeapUsage')).usedSize
        if(smoke){
            console.log(await evaluate('navigator.userAgent'))
            if(wasm){
                for(const name of Object.keys(tabX)){
                    await go(name)
                    await capture(out+'/'+name+'.png')
                }
                await go('Journal')
                await click(976,28)
                await settled('true')
                await capture(out+'/Select.png')
                await click(961,92)
                await settled(state+'.theme === "1"')
                await click(1299,80)
                await settled(state+'.editing === "true"')
                await call('Input.insertText',{text:'Synthetic lighthouse'})
                await settled("true")
                await click(1010,380)
                await settled(state+'.count === "14" && '+state+'.editing === "false"')
                await click(1160,28)
                await settled("true") // Wait for the focused canvas input handler.
                await call('Input.insertText',{text:'Synthetic lighthouse'})
                await settled("true")
                await wait(state+'.count === "1"')
            } else await capture(out+'/Baseline.png')
        }
        return result
    })
}

function median(values) {
    const sorted=values.toSorted((a,b)=>a-b)
    return Math.round((sorted[Math.floor((sorted.length-1)/2)]+sorted[Math.floor(sorted.length/2)])*5)/10
}

const child=spawn(process.env.PWQ_SERVER || 'target/server/debug/quill_server',['--demo-only'],
    {env:{...process.env,PWQ_LISTEN:'127.0.0.1:0'},stdio:['ignore','pipe','inherit']})
const exited=once(child,'exit')
let server
try {
    const lines=createInterface({input:child.stdout})
    const [line]=await Promise.race([once(lines,'line'),exited.then(()=>{throw Error('Demo failed to start')})])
    const origin='http://'+line.match(/127\.0\.0\.1:\d+$/)[0]
    server=await serve(origin,variant)
    const samples={dom:[],gpui:[]}
    for(let i=0;i<runs;i++){
        for(const kind of i%2?['gpui','dom']:['dom','gpui']){
            const wasm=kind==='gpui'
            const sample=await measure(wasm?server.url:origin+'/demo#pwq-demo',wasm,i===0)
            console.log(kind,sample)
            samples[kind].push(sample)
        }
    }
    for (const [kind,results] of Object.entries(samples)){
        console.log(kind,'median',Object.fromEntries(Object.keys(results[0]).map(key=>[key,median(results.map(r=>r[key]))])))
    }
    // Switch adapters without changing any view or control. Exercise the real server projection.
    await withBrowser(server.url+'?source=demo',async({wait,click,capture,evaluate})=>{
        await wait('document.body.dataset.count === "13"')
        await click(321,81)
        await wait('document.body.dataset.neighbours === "8"')
        await click(1299,80)
        await capture(out+'/ReadOnly.png')
        assert.equal(await evaluate('document.body.dataset.editing'),'false')
    })
    console.log('Read-only server snapshot passed')
    for(const scale of [1,1.5,2]){
        await withBrowser(server.url,async({wait,click,evaluate})=>{
            await wait('document.body.dataset.tab === "Journal"')
            await click(321,81)
            await wait('document.body.dataset.neighbours === "8"')
            const size=await evaluate(`(()=>{
                const {width,height}=document.querySelector('canvas')
                return {width,height,dpr:devicePixelRatio,rgbaBytes:width*height*4,linear:Number(document.body.dataset.linear)}
            })()`)
            console.log('DPR',scale,size)
            assert(size.width>0 && size.height>0)
        },scale)
    }
} finally {
    server?.close()
    if(child.pid && child.exitCode===null)child.kill()
}
