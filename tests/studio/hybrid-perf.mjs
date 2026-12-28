// Use actual hashed assets, response headers and controller data. No rewritten
// JavaScript, exposed performance endpoints, external profiles or recordings.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {parseArgs} from 'node:util'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {browserMemory} from './browser-memory.mjs'
import {serve,activate} from './portal-host.mjs'

// Clients share the same demo and session.
const {values,positionals}=parseArgs({allowPositionals:true,options:{
    clients:{type:'string'},browsers:{type:'string'},idle:{type:'boolean'}
}})
const runs=Number(positionals[0]??5)
assert(positionals.length<=1&&Number.isInteger(runs)&&runs>=1&&runs<=30,'Expected 1–30 rounds')
function selection(option,choices){
    const selected=option?.split(',')??choices
    assert(selected.every(value=>choices.includes(value)) && new Set(selected).size===selected.length,
        'Expected a subset of '+choices.join(','))
    return selected
}
const clients=selection(values.clients,['classic','portal','hybrid'])
const browsers=selection(values.browsers,['firefox','chrome'])
// Keep the slow reclamation probe separate from the normal repeat visit.
// Each profile runs a single probe or a pair of cold and cached visits.
const stages=values.idle?['idle']:['cold','repeat']
const out=values.idle?'dist/hybrid-perf/idle':'dist/hybrid-perf'
await mkdir(out,{recursive:true})
const frame=condition=>`new Promise((resolve,reject)=>{
    const deadline=performance.now()+20000
    function check(){
        if(${condition})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now())))
        else if(performance.now()>deadline)reject(Error('Timed out waiting for a frame'))
        else requestAnimationFrame(check)
    }
    check()
})`
const resources=`performance.getEntriesByType('resource').map(r=>({
    name:new URL(r.name).pathname.split('/').pop(),size:r.transferSize?r.encodedBodySize:0
}))`
const key=label=>`[...document.querySelectorAll('.section-tabs button,[data-section-tabs] button,[data-knowledge-nav] button')].find(b=>b.textContent==='${label}')`
const footprint=sample=>sample.physical??sample.rss
async function measureRetention(pid,openBoard,openGraph){
    // Compare the same page before and after Graph. Do not force collection.
    await openBoard()
    const board=await browserMemory(pid)
    const cycles=[]
    for(let index=0;index<3;index++){
        const time=await openGraph()
        const open=await browserMemory(pid)
        await openBoard()
        const start=performance.now()
        const left=await browserMemory(pid)
        cycles.push({time,open,left})
        if(index===0){
            // Account for the settling delay in browserMemory and log the
            // actual elapsed time in case the browser or OS schedules late.
            await delay(9000)
            cycles[0].idle=await browserMemory(pid)
            cycles[0].idleMs=performance.now()-start
        }
    }
    return {board,cycles}
}
async function sample(host,client,url,round,rows){
    const {evaluate,pid,visit,wait}=host
    const classic=client==='classic',hybrid=client==='hybrid'
    const repeat=new URL(url)
    repeat.searchParams.set('repeat','1')
    for(const stage of stages){
        if(stage==='repeat')await visit(repeat.href)
        const first=await evaluate(frame(classic?
            "document.querySelector('.section-tabs [aria-pressed=true]')?.textContent==='Transcript'":
            `document.querySelector('#pwq-loading')?.hidden && document.querySelectorAll('article').length===12 && ${hybrid?"document.querySelector('#pwq-reader article')":"document.querySelector('body > canvas')?.width"}`))
        const responseStart=await evaluate("performance.getEntriesByType('navigation')[0].responseStart")
        const initial=await browserMemory(pid)
        const assets=await evaluate(resources)
        if(hybrid){
            assert.equal(assets.filter(r=>r.name.endsWith('.wasm')).length,1)
            assert.equal(await evaluate('!!document.querySelector("canvas")'),false)
        }
        if(!classic)await activate(host,'Knowledge')
        await wait(key('Graph')+'!=null')
        // Take the click timestamp in the page, excluding driver round trips.
        const graphReady={
            hybrid:"document.querySelector('body.graph-svg-ready .constellation svg.graph-paths')",
            classic:"document.querySelectorAll('.neighbour').length===8",
            portal:"document.querySelector('canvas select[aria-label=\"Centre graph on entry\"]')"
        }[client]
        const openGraph=async()=>{
            const elapsed=await evaluate(`(async()=>{
                const start=performance.now();
                ${key('Graph')}.click()
                return await ${frame(graphReady)}-start
            })()`)
            if(hybrid)assert.equal(await evaluate('!!document.querySelector("canvas")'),false)
            return elapsed
        }
        const openBoard=async()=>{
            await evaluate(key('Board')+'.click()')
            await wait(key('Board')+'.getAttribute("aria-pressed")==="true" && !('+graphReady+')')
        }
        const retention=values.idle?await measureRetention(pid,openBoard,openGraph):null
        const graph=retention?.cycles[0].time??await openGraph()
        const after=retention?.cycles[0].open??await browserMemory(pid)
        const all=await evaluate(resources)
        const bytes=list=>list.filter(r=>r.name.endsWith('.wasm')).reduce((sum,r)=>sum+r.size,0)
        if(!classic){
            assert.equal(all.filter(r=>r.name.endsWith('.wasm')).length,1,'Graph must reuse the application runtime')
            if(stage==='repeat')assert.equal(bytes(all),0,'Repeated WASM transfer')
        }
        if(!retention)await openBoard()
        const revisit=retention?.cycles[1].time??await openGraph()
        const row={client,round,stage,first,responseStart,afterByte:first-responseStart,graph,revisit,initial,after,
            initialWasm:bytes(assets),graphWasm:bytes(all)-bytes(assets),...retention}
        rows.push(row)
        console.log(client,round,stage,first,graph,revisit,footprint(initial),footprint(after))
    }
}
for(const name of browsers){
    const browser=name==='firefox'?withFirefox:withBrowser
    const rows=[]
    for(let round=0;round<runs;round++){
        for(let i=0;i<clients.length;i++){
            const client=clients[(round+i)%clients.length]
            process.env.PWQ_PORTAL_DIR={classic:'',portal:'dist/portal',hybrid:'dist/hybrid'}[client]
            await serve(null,async base=>{
                const url=new URL(base)
                await browser(url.href+'#pwq-demo',host=>sample(host,client,url,round,rows))
            })
            await writeFile(out+'/'+name+'.json',JSON.stringify(rows,null,2)+'\n')
        }
    }
    for(const client of clients)for(const stage of stages){
        const data=rows.filter(r=>r.client===client && r.stage===stage)
        const median=fn=>{
            const sorted=data.map(fn).sort((a,b)=>a-b)
            return Math.round((sorted[Math.floor((runs-1)/2)]+sorted[Math.floor(runs/2)])/2)
        }
        const result={name,client,stage}
        for(const k of ['first','afterByte','graph','revisit','initialWasm','graphWasm'])result[k]=median(r=>r[k])
        for(const k of ['initial','after'])result[k]=median(r=>footprint(r[k]))
        if(values.idle){
            result.board=median(r=>footprint(r.board))
            result.idleMs=median(r=>r.cycles[0].idleMs)
            result.idle=median(r=>footprint(r.cycles[0].idle))
            // Paired deltas, before rounding. Keep negative values to expose noise.
            result.openDelta=median(r=>footprint(r.cycles[0].open)-footprint(r.board))
            result.idleDelta=median(r=>footprint(r.cycles[0].idle)-footprint(r.board))
            result.cycles=data[0].cycles.map((_,i)=>({
                time:median(r=>r.cycles[i].time),
                open:median(r=>footprint(r.cycles[i].open)),
                left:median(r=>footprint(r.cycles[i].left))
            }))
        }
        console.log('median',JSON.stringify(result))
    }
}
