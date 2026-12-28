// Same fixture, first tab and HTTP policy. Only local synthetic demo data.
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdir,writeFile} from 'node:fs/promises'
import {createInterface} from 'node:readline'
import {cacheHost} from './cache-host.mjs'
import {activate} from './portal-host.mjs'
import {browserMemory} from './browser-memory.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'

const runs=Number(process.argv[2]||5)
assert(Number.isInteger(runs)&&runs>0&&runs<=30)
const firefox=process.argv.includes('--firefox')
const browser=firefox?withFirefox:withBrowser
const name=firefox?'firefox':'chrome'
const out='dist/portal-perf/'+name
await mkdir(out,{recursive:true})
const rows=[]
const mib=1024*1024
const median=values=>{
    const sorted=values.toSorted((a,b)=>a-b)
    return (sorted[Math.floor((values.length-1)/2)]+sorted[Math.floor(values.length/2)])/2
}
async function measure(host,client,round){
    const gpui=client==='portal'
    const url=gpui?host.preview:host.baseline
    host.requests.length=0
    await browser(url+'#pwq-demo',async({visit,evaluate,click,call,pid,capture,wait})=>{
        const frame=condition=>evaluate(`new Promise((resolve,reject)=>{
            const start=performance.now()
            function tick(){
                if(${condition})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
                else if(performance.now()-start>10000)reject(Error('View not ready'))
                else requestAnimationFrame(tick)
            }
            tick()
        })`)
        const memory=async()=>{
            const result=await browserMemory(pid)
            if(call)result.js=(await call('Runtime.getHeapUsage')).usedSize/mib
            if(gpui){
                result.wasm=await evaluate(`(()=>{
                    document.dispatchEvent(new Event('capacity'))
                    return Number(document.body.dataset.capacity)
                })()`)/mib
                assert(result.wasm>0)
            }
            return result
        }
        const fetched=new Set()
        for(const [index,stage] of ['cold','repeat','third'].entries()){
            if(index)await visit(url+'?visit='+index)
            const first=await frame(gpui?
                `document.querySelector('#pwq-loading')?.hidden && document.querySelector('canvas')?.width && sessionStorage.getItem('pwq.lantern-demo.v1')`:
                "document.querySelector('.section-tabs [aria-pressed=true]')?.textContent === 'Transcript'")
            if(!index&&!round)console.log(client,await evaluate('[navigator.userAgent,innerWidth,innerHeight,devicePixelRatio]'))
            const transcript=await memory()
            if(!round&&index===2)await capture(out+'/'+client+'-transcript.png')
            if(gpui){
                await activate({wait,evaluate},'Knowledge')
                await activate({wait,evaluate},'Graph')
            }else{
                const [x,y]=await evaluate(`(()=>{
                    const b=[...document.querySelectorAll('.section-tabs button')].find(x=>x.textContent==='Graph')
                    const r=b.getBoundingClientRect()
                    return [Math.round(r.x+r.width/2),Math.round(r.y+r.height/2)]
                })()`)
                await click(x,y)
            }
            await frame(gpui?`document.querySelector('canvas select[aria-label="Centre graph on entry"]')` :"document.querySelectorAll('.neighbour').length === 8")
            const graph=await memory()
            if(!round&&index===2)await capture(out+'/'+client+'-graph.png')
            const traffic=host.requests.splice(0)
            const assets=traffic.filter(r=>r.immutable)
            if(!index)assert(assets.some(r=>r.br && r.path.endsWith(gpui?'.wasm':'.js')))
            // A lazy illustration may first scroll into Firefox's load margin
            // on a later visit. Only a second request for the same URL is a miss.
            for(const asset of assets){
                assert(!fetched.has(asset.path),'Immutable asset refetched '+asset.path)
                fetched.add(asset.path)
            }
            assert(traffic.some(r=>r.path.endsWith('.html')))
            const row={client,round,stage,first,transcript,graph,traffic}
            console.log(JSON.stringify(row))
            rows.push(row)
        }
    })
}

const server=spawn(process.env.PWQ_SERVER||'target/server/debug/quill_server',['--demo-only'],{
    env:{PATH:process.env.PATH,PWQ_PORTAL_DIR:'dist/portal',PWQ_LISTEN:'127.0.0.1:0'},stdio:['ignore','pipe','inherit']})
const exit=once(server,'exit')
let host
try{
    const [line]=await Promise.race([once(createInterface({input:server.stdout}),'line'),exit.then(()=>[''])])
    assert.match(line,/127\.0\.0\.1:\d+$/)
    host=await cacheHost('http://'+line.split(' ').at(-1),'portal')
    for(let round=0;round<runs;round++){
        for(const client of round%2?['portal','classic']:['classic','portal'])await measure(host,client,round)
    }
    await writeFile(out+'/visits.json',JSON.stringify(rows,null,2))
    for(const client of ['classic','portal'])for(const stage of ['cold','repeat','third']){
        const data=rows.filter(row=>row.client===client&&row.stage===stage)
        const stat=f=>Number(median(data.map(f)).toFixed(2))
        const summary={client,stage,ms:stat(r=>r.first),bytes:stat(r=>r.traffic.reduce((n,s)=>n+s.bytes,0))}
        for(const view of ['transcript','graph'])for(const key of Object.keys(data[0][view])){
            summary[view+'_'+key]=stat(r=>r[view][key])
        }
        console.log('median',JSON.stringify(summary))
    }
}finally{
    host?.close()
    if(server.pid&&server.exitCode===null)server.kill()
}
