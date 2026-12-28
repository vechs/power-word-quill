// Compare in-view updates and new documents in fresh disposable Firefox
// profiles. Both visit the same screens in the same order on one local tab.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {browserMemory} from './browser-memory.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'

const out='dist/portal-perf/lifetime'
await mkdir(out,{recursive:true})
const samples=[]
const button=label=>`[...document.querySelectorAll('canvas button')].find(b=>b.textContent===${JSON.stringify(label)})`

// Measure process churn without capturing command lines or identifying other
// apps. Helpers can include GPU, network and utility processes as well as tabs.
function children(root){
    const table=execFileSync('ps',['-axo','pid=,ppid=,rss='],{encoding:'utf8'}).trim()
        .split('\n').map(line=>line.trim().split(/\s+/).map(Number))
    const ids=new Set([root])
    for(const p of ids)for(const [pid,parent] of table)if(parent===p)ids.add(pid)
    ids.delete(root)
    const largest=Math.max(0,...table.filter(([pid])=>ids.has(pid)).map(([, ,rss])=>rss))
    return {ids,largest:largest/1024}
}

await serve(null,async url=>{
    for(const mode of ['switch','navigate']){
        await withFirefox(url+'#pwq-demo',async({evaluate,wait,visit,pid})=>{
            const ready=label=>wait(`document.querySelector('#pwq-loading')?.hidden && ${button(label)}?.getAttribute('aria-pressed')==='true'`)
            await ready('Transcript')
            let previous=new Set()
            let documentTime=await evaluate('performance.timeOrigin')
            const sample=async(step,view)=>{
                const memory=await browserMemory(pid)
                const {ids,largest}=children(pid)
                const retained=[...ids].filter(id=>previous.has(id)).length
                previous=ids
                const stats=await evaluate(`({
                    history:history.length,
                    canvases:document.querySelectorAll('canvas').length,
                    elements:document.querySelectorAll('canvas *').length,
                    wasmFetches:performance.getEntriesByType('resource').filter(r=>r.name.endsWith('.wasm') && r.transferSize>0).length
                })`)
                assert.equal(stats.canvases,1)
                const row={mode,step,view,...memory,...stats,helpers:ids.size,retained,largestHelperRss:largest}
                samples.push(row)
                console.log(JSON.stringify(row))
            }
            await sample(0,'Transcript')
            for(let i=1;i<=20;i++){
                const target=i%2?'Notebook':'Transcript'
                if(mode==='navigate'){
                    await visit(url+'?lifetime='+i+'#pwq-demo')
                    await ready('Transcript')
                }
                const now=await evaluate('performance.timeOrigin')
                assert.equal(now!==documentTime,mode==='navigate','Unexpected document lifetime')
                documentTime=now
                if(mode==='switch'||target!=='Transcript'){
                    await evaluate(button(target)+'.click()')
                    await ready(target)
                }
                await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
                if(i%5===0)await sample(i,target)
            }
            await delay(5000)
            await sample('idle','Transcript')
        })
    }
})
await writeFile(out+'/firefox.json',JSON.stringify(samples,null,2))
