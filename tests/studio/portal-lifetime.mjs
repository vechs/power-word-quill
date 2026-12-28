// Compare in-view updates and new documents in fresh disposable browser
// profiles. Both visit the same screens in the same order on one local tab.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {mkdir,writeFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {browserMemory} from './browser-memory.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'

const out='dist/portal-perf/lifetime'
await mkdir(out,{recursive:true})
const button=label=>`[...document.querySelectorAll('[data-section-tabs] button[data-control], [data-knowledge-nav] button[data-control]')].find(b=>b.textContent===${JSON.stringify(label)})`
const ready=label=>`document.querySelector('#pwq-loading')?.hidden && ${button(label)}?.getAttribute('aria-pressed')==='true'`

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

// Count GPUI separately from 2D presentation layers. A cached WASM binary
// can still be instantiated more than once without another network request.
const canvas="document.querySelector('body > canvas')"
async function rememberDocument({evaluate,wait}){
    await wait(ready('Transcript'))
    return evaluate(`(()=>{
        window.pwqProbeCanvas=${canvas}
        return performance.timeOrigin
    })()`)
}
async function assertMounted({evaluate}){
    assert(await evaluate(`!!window.pwqProbeCanvas && window.pwqProbeCanvas===${canvas}`),'Replaced GPUI canvas')
    assert.equal(await evaluate("performance.getEntriesByName('pwq-wasm-ready','mark').length"),1,'Expected one WASM start per document')
}

// Exercise real history traversal after the final idle sample so that graph
// layout and images cannot skew the transcript and notebook comparison.
async function checkHistory(host){
    const {evaluate,wait}=host
    for(const label of ['Knowledge','Board','Graph']){
        await evaluate(button(label)+'.click()')
        await wait(ready(label==='Knowledge'?'Journal':label))
        await assertMounted(host)
    }
    for(const [direction,labels] of [
        ['back',['Board','Journal','Transcript']],
        ['forward',['Journal','Board','Graph']]
    ]){
        for(const label of labels){
            await evaluate('history.'+direction+'()')
            await wait(ready(label))
            await assertMounted(host)
        }
    }
}

async function measure(url,name,browser){
    const samples=[]
    for(const mode of ['switch','navigate']){
        await browser(url+'#pwq-demo',async host=>{
            const {evaluate,visit,pid}=host
            let previous=new Set()
            let documentTime=await rememberDocument(host)
            const transitionMs=[]
            const sample=async(step,view)=>{
                const memory=await browserMemory(pid)
                const {ids,largest}=children(pid)
                const retained=[...ids].filter(id=>previous.has(id)).length
                previous=ids
                const stats=await evaluate(`({
                    history:history.length,
                    canvases:document.querySelectorAll('body > canvas').length,
                    elements:document.querySelectorAll('canvas *').length,
                    wasmFetches:performance.getEntriesByType('resource').filter(r=>r.name.endsWith('.wasm') && r.transferSize>0).length
                })`)
                assert.equal(stats.canvases,1)
                await assertMounted(host)
                const row={mode,step,view,...memory,...stats,helpers:ids.size,retained,largestHelperRss:largest,
                    transitionMs:transitionMs.splice(0)}
                samples.push(row)
                console.log(name,JSON.stringify(row))
            }
            await sample(0,'Transcript')
            for(let i=1;i<=20;i++){
                const target=i%2?'Notebook':'Transcript'
                if(mode==='navigate'){
                    await visit(url+'?lifetime='+i+'#pwq-demo')
                    const time=await rememberDocument(host)
                    assert.notEqual(time,documentTime,'Expected a fresh document')
                    documentTime=time
                }
                // Measure from the click or the new navigation's time origin
                // to two frames after the destination becomes active. Exclude
                // memory sampling delays and subsequent WebDriver assertions.
                const elapsed=await evaluate(`new Promise((resolve,reject)=>{
                    const start=${mode==='switch'?'performance.now()':'0'};
                    ${mode==='switch'||target!=='Transcript'?button(target)+'.click()':''}
                    function frame(){
                        if(${ready(target)})requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(performance.now()-start)))
                        else if(performance.now()-start>10000)reject(Error('View not ready'))
                        else requestAnimationFrame(frame)
                    }
                    frame()
                })`)
                assert(Number.isFinite(elapsed)&&elapsed>=0)
                transitionMs.push(elapsed)
                await assertMounted(host)
                if(i%5===0)await sample(i,target)
            }
            await delay(5000)
            await sample('idle','Transcript')
            if(mode==='switch')await checkHistory(host)
        })
    }
    await writeFile(out+'/'+name+'.json',JSON.stringify(samples,null,2))
}
const browsers={chrome:withBrowser,firefox:withFirefox}
const names=process.argv.length===2?Object.keys(browsers):process.argv.slice(2).map(flag=>{
    assert(['--chrome','--firefox'].includes(flag),'Use --chrome, --firefox or no arguments for both')
    return flag.slice(2)
})
await serve(null,async url=>{
    for(const name of names)await measure(url,name,browsers[name])
})
