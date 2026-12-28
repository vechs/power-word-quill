// Normal revisits, never hard reloads. Count the actual HTTP responses on the
// server so a decoded resource reused by the browser doesn't count as a download.
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import {cacheHost} from './cache-host.mjs'
import {withBrowser} from './browser.mjs'

const runs=Number(process.argv[2] || 5)
assert(Number.isInteger(runs) && runs>=1 && runs<=30)
const firefox=process.argv.includes('--firefox')
const browser=firefox?(await import('./firefox.mjs')).withFirefox:withBrowser
const variant=process.argv.includes('--release')?'studio':'studio-oz'
const samples={}
async function visitPair(host,kind,index) {
    const wasm=kind==='preview'
    const page=n=>host[kind]+(n?'?visit='+n:wasm?'':'#pwq-demo')
    host.sample()
    host.requests.length=0
    await browser(page(0),async({visit,evaluate,click})=>{
        if(!index)console.log(kind,await evaluate('navigator.userAgent'))
        const frame = condition => evaluate(`new Promise((resolve,reject)=>{
            const start=performance.now()
            function done(){
                if(${condition})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
                else if(performance.now()-start>9000)reject(Error('View failed to appear'))
                else requestAnimationFrame(done)
            }
            done()
        })`)
        for(const [n,stage] of ['cold','repeat','changed'].entries()){
            if(n===2){
                if(!wasm || index>0)break
                // A third navigation changes only the data, without a new build.
                host.sample(true)
            }
            if(n)await visit(page(n))
            const first=await frame(wasm?`document.body.dataset.count === "${n===2?14:13}"`:
                "document.querySelector('.section-tabs [aria-pressed=true]')?.textContent === 'Transcript'")
            const [x,y]=wasm?[321,81]:await evaluate(`(()=>{
                const b=[...document.querySelectorAll('.section-tabs button')].find(x=>x.textContent==='Graph')
                const r=b.getBoundingClientRect()
                return [Math.round(r.x+r.width/2),Math.round(r.y+r.height/2)]
            })()`)
            await click(x,y)
            const graph=await frame(wasm?"document.body.dataset.neighbours === '8'":
                "document.querySelectorAll('.neighbour').length === 8")
            const requests=host.requests.splice(0)
            const assets=requests.filter(r=>r.immutable)
            const row={first,graph,body:requests.reduce((n,r)=>n+r.bytes,0),
                staticBody:assets.reduce((n,r)=>n+r.bytes,0),
                wasmBody:assets.find(r=>r.path.endsWith('.wasm'))?.bytes||0}
            if(!index)console.log(kind,stage,JSON.stringify({row,requests}))
            assert(requests.some(r=>r.path.endsWith('.html')))
            if(wasm)assert.equal(requests.filter(r=>r.path.endsWith('.json')).length,1)
            if(n===0)assert(assets.some(r=>r.br && r.path.endsWith(wasm?'.wasm':'.js')))
            if(n>0)assert.equal(row.staticBody,0,'Browser re-fetched immutable assets')
            ;(samples[kind+' '+stage]??=[]).push(row)
        }
    })
}

const child=spawn(process.env.PWQ_SERVER || 'target/server/debug/quill_server',['--demo-only'],
    {env:{...process.env,PWQ_LISTEN:'127.0.0.1:0'},stdio:['ignore','pipe','inherit']})
const exited=once(child,'exit')
let host
try{
    const lines=createInterface({input:child.stdout})
    const [line]=await Promise.race([once(lines,'line'),exited.then(()=>{throw Error('Demo failed to start')})])
    host=await cacheHost('http://'+line.match(/127\.0\.0\.1:\d+$/)[0],variant)
    for(let i=0;i<runs;i++){
        for(const kind of i%2?['preview','baseline']:['baseline','preview'])await visitPair(host,kind,i)
    }
    for(const [name,rows] of Object.entries(samples)){
        const stats={}
        for(const key of Object.keys(rows[0])){
            const sorted=rows.map(row=>row[key]).sort((a,b)=>a-b)
            stats[key]=Math.round((sorted[Math.floor((rows.length-1)/2)]+sorted[Math.floor(rows.length/2)])*5)/10
        }
        console.log(name,rows.length,'median',JSON.stringify(stats))
    }
}finally{
    host?.close()
    if(child.pid && child.exitCode===null)child.kill()
}
