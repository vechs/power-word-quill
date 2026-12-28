// Compare actual server cache policies on local, signed-out and demo routes.
// No credentials or mutations. Use only loopback PWQ preview instances.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {withPreviews} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {browserMemory} from './browser-memory.mjs'
const runs=Number(process.argv[2]||5)
assert(Number.isInteger(runs)&&runs>0&&runs<=30)
const out='dist/portal-perf/direct'
await mkdir(out,{recursive:true})
const rows=[]
async function compare(login,demo){
    for(const [screen,path] of [['login',login],
        ['demo',demo]]){
        assert.match(path,/^http:\/\/127\.0\.0\.1:\d+\/(demo)?$/)
        for(let round=0;round<runs;round++){
            for(const client of round%2?['portal','classic']:['classic','portal']){
                const portal=client==='portal'
                const url=path+'?'+(portal?'':'classic=1&')+'visit='
                await withBrowser(url+'1'+(screen==='demo'?'#pwq-demo':''),async({evaluate,visit,pid})=>{
                    for(const stage of ['cold','repeat']){
                        if(stage==='repeat')await visit(url+'2')
                        const ready=portal?'document.querySelector("#pwq-loading")?.hidden && (document.querySelector("canvas")?.width || document.querySelector("#pwq-reader form"))':
                            screen==='demo'?'document.querySelector(".section-tabs [aria-pressed=true]")':'document.querySelector("#login input")'
                        const first=await evaluate(`new Promise((resolve,reject)=>{
                            function tick(){
                                if(${ready})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
                                else if(performance.now()>10000)reject(Error('View not ready'))
                                else requestAnimationFrame(tick)
                            }
                            tick()
                        })`)
                        const memory=await browserMemory(pid)
                        const traffic=await evaluate(`performance.getEntriesByType('navigation').concat(performance.getEntriesByType('resource'))
                            .map(r=>({path:new URL(r.name).pathname,bytes:r.transferSize?r.encodedBodySize:0}))`)
                        const bytes=traffic.reduce((total,r)=>total+r.bytes,0)
                        assert(bytes>0)
                        const row={screen,round,client,stage,first,bytes,...memory,traffic}
                        rows.push(row)
                        console.log(screen,round,client,stage,first,bytes,memory.physical)
                    }
                })
            }
        }
    }
    await writeFile(out+'/visits.json',JSON.stringify(rows,null,2))
}
if(process.argv.includes('--isolated'))await withPreviews(compare)
else await compare(process.env.PWQ_LOGIN_URL || 'http://127.0.0.1:8710/',process.env.PWQ_DEMO_URL || 'http://127.0.0.1:8711/demo')
