// Use actual hashed assets, response headers and controller data. No rewritten
// JavaScript, exposed performance endpoints, external profiles or recordings.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {browserMemory} from './browser-memory.mjs'
import {serve,activate} from './portal-host.mjs'

const runs=Number(process.argv[2]||5)
assert(Number.isInteger(runs)&&runs>=1&&runs<=30)
const out='dist/hybrid-perf'
await mkdir(out,{recursive:true})
const clients=['classic','portal','hybrid']
const frame=condition=>`new Promise((resolve,reject)=>{
    function check(){
        if(${condition})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
        else if(performance.now()>20000)reject(Error('Timed out waiting for a frame'))
        else requestAnimationFrame(check)
    }
    check()
})`
const resources=`performance.getEntriesByType('resource').map(r=>({
    name:new URL(r.name).pathname.split('/').pop(),size:r.transferSize?r.encodedBodySize:0
}))`
const key=label=>`[...document.querySelectorAll('.section-tabs button,[data-section-tabs] button,[data-knowledge-nav] button')].find(b=>b.textContent==='${label}')`
async function sample(host,client,url,round,rows){
    const {evaluate,pid,visit,wait}=host
    const classic=client==='classic',hybrid=client==='hybrid'
    for(const stage of ['cold','repeat']){
        if(stage==='repeat')await visit(url+'?repeat=1')
        const first=await evaluate(frame(classic?
            "document.querySelector('.section-tabs [aria-pressed=true]')?.textContent==='Transcript'":
            `document.querySelector('#pwq-loading')?.hidden && document.querySelectorAll('article').length===12 && ${hybrid?"document.querySelector('#pwq-reader article')":"document.querySelector('body > canvas')?.width"}`))
        const responseStart=await evaluate("performance.getEntriesByType('navigation')[0].responseStart")
        const initial=await browserMemory(pid)
        const assets=await evaluate(resources)
        if(hybrid){
            assert(!assets.some(r=>r.name.includes('graph')))
            assert.equal(await evaluate('!!document.querySelector("canvas")'),false)
        }
        if(!classic)await activate(host,'Knowledge')
        await wait(key('Graph')+'!=null')
        // Take the click timestamp in the page, excluding driver round trips.
        const graphReady=hybrid?"document.body.classList.contains('graph-ready')":classic?
            "document.querySelectorAll('.neighbour').length===8":
            "document.querySelector('canvas select[aria-label=\"Centre graph on entry\"]')"
        const openGraph=()=>evaluate(`(async()=>{
            const start=performance.now();
            ${key('Graph')}.click()
            return await ${frame(graphReady)}-start
        })()`)
        const graph=await openGraph()
        const after=await browserMemory(pid)
        const all=await evaluate(resources)
        const bytes=list=>list.filter(r=>r.name.endsWith('.wasm')).reduce((sum,r)=>sum+r.size,0)
        if(!classic){
            assert.equal(all.filter(r=>r.name.endsWith('.wasm')).length,hybrid?2:1)
            if(stage==='repeat')assert.equal(bytes(all),0,'Repeated WASM transfer')
        }
        await evaluate(key('Board')+'.click()')
        await wait(key('Board')+'.getAttribute("aria-pressed")==="true"')
        const revisit=await openGraph()
        const row={client,round,stage,first,responseStart,afterByte:first-responseStart,graph,revisit,initial,after,
            initialWasm:bytes(assets),graphWasm:bytes(all)-bytes(assets)}
        rows.push(row)
        console.log(client,round,stage,first,graph,revisit,initial.physical,after.physical)
    }
}
for(const [name,browser] of [['firefox',withFirefox],['chrome',withBrowser]]){
    const rows=[]
    for(let round=0;round<runs;round++){
        for(let i=0;i<clients.length;i++){
            const client=clients[(round+i)%clients.length]
            process.env.PWQ_PORTAL_DIR=client==='classic'?'':'dist/'+client
            await serve(null,async base=>{
                const url=base
                await browser(url+'#pwq-demo',host=>sample(host,client,url,round,rows))
            })
            await writeFile(out+'/'+name+'.json',JSON.stringify(rows,null,2)+'\n')
        }
    }
    for(const client of clients)for(const stage of ['cold','repeat']){
        const data=rows.filter(r=>r.client===client && r.stage===stage)
        const median=fn=>{
            const sorted=data.map(fn).sort((a,b)=>a-b)
            return Math.round((sorted[Math.floor((runs-1)/2)]+sorted[Math.floor(runs/2)])/2)
        }
        const result={name,client,stage}
        for(const k of ['first','afterByte','graph','revisit','initialWasm','graphWasm'])result[k]=median(r=>r[k])
        for(const k of ['initial','after'])result[k]=median(r=>r[k].physical??r[k].rss)
        console.log('median',JSON.stringify(result))
    }
}
