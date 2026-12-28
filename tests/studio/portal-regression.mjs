// Compare paired local measurements from the same machine and browser builds.
// Never compare individual timing samples, or add WASM or JS to process totals.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {join} from 'node:path'

const [reference,current='dist/portal-perf']=process.argv.slice(2)
assert(reference,'Supply the approved portal-perf directory, then optionally the candidate directory')
const failures=[]
const median=values=>{
    assert(values.length>=5 && values.every(Number.isFinite),'Expected at least five complete samples')
    const sorted=values.toSorted((a,b)=>a-b)
    return (sorted[Math.floor((sorted.length-1)/2)]+sorted[Math.floor(sorted.length/2)])/2
}
for(const host of ['chrome','firefox','direct']){
    const samples=await Promise.all([reference,current].map(async dir=>
        JSON.parse(await readFile(join(dir,host,'visits.json'),'utf8'))))
    const direct=host==='direct'
    for(const screen of direct?['login','demo']:[undefined]){
        for(const stage of direct?['cold','repeat']:['cold','repeat','third']){
            const label=[host,screen,stage].filter(Boolean).join(' ')
            const pair=samples.map(rows=>rows.filter(r=>r.client==='portal'&&r.screen===screen&&r.stage===stage))
            assert.equal(pair[0].length,pair[1].length,label+' sample counts differ')
            for(const rows of pair)assert.equal(new Set(rows.map(r=>r.round)).size,rows.length)
            const check=(metric,read,relative,absolute)=>{
                const [old,next]=pair.map(rows=>median(rows.map(read)))
                const limit=old+Math.max(absolute,old*relative)
                console.log(label,metric,old.toFixed(1),'→',next.toFixed(1))
                if(next>limit)failures.push(label+' '+metric+' exceeds '+limit.toFixed(1))
            }
            check('ready ms',r=>r.first,0.25,25)
            check('physical MiB',r=>direct?r.physical:r.transcript.physical,0.15,32)
            if(!direct){
                check('Graph MiB',r=>r.graph.physical,0.15,32)
                check('WASM capacity MiB',r=>r.graph.wasm,0.1,2)
                if(stage!=='cold')for(const r of pair[1]){
                    assert(!r.traffic.some(asset=>asset.immutable),label+' refetched static code')
                }
            }
            check('response bytes',r=>direct?r.bytes:r.traffic.reduce((sum,asset)=>sum+asset.bytes,0),
                0.1,stage==='cold'?32768:1024)
        }
    }
}
assert.deepEqual(failures,[],'Review benchmark regressions: '+failures.join(', '))
