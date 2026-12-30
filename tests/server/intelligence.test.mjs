import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const source=readFileSync(new URL('../../crates/quill_server/web/intelligence.js',import.meta.url),'utf8')
const {evidenceRanges,filterDialogue,intelligenceEvidence,workerLine}=runInNewContext(
    source+'\n;({evidenceRanges,filterDialogue,intelligenceEvidence,workerLine})',{TextEncoder})

test('Evidence ranges preserve order and restart numbering at the citation limit',()=>{
    const lines=Array.from({length:260},(_,id)=>({id,text:'One line.'}))
    const ranges=evidenceRanges(lines,500)
    assert.deepEqual(Array.from(ranges,r=>r.length),[128,128,4])
    assert.deepEqual(Array.from(ranges.flat()),lines)
    assert.equal(evidenceRanges([],500).length,0)
})

test('Sizes count escaped JSON, separators and UTF-8, isolating oversized lines',()=>{
    const row={speaker:'Taylor',text:'"灯"\n'.repeat(6000)}
    const body=JSON.stringify([workerLine(row,1),workerLine(row,2)])
    const overhead=131072-Buffer.byteLength(body)+2
    assert.equal(evidenceRanges([row,row],overhead).length,1)
    assert.equal(evidenceRanges([row,row],overhead+1).length,2)
    const huge={text:'灯'.repeat(49000)}
    assert.deepEqual(Array.from(evidenceRanges([row,huge,row],500),r=>r.length),[1,1,1])
})

test('Only spoken evidence and permitted fields reach the worker',()=>{
    const row={id:'a',text:'Across the bay',actor:'Finch',speaker:'Robin',notes:['private'],time:'12:00',tag:'ic'}
    const lines=[row,{...row,foundry:true},{...row,source:'Foundry'},{...row,text:' '}]
    const evidence=intelligenceEvidence(lines,new Set(['a']))
    assert.equal(evidence.length,1)
    for(const query of ['  FINCH ','robin','BAY'])assert.equal(filterDialogue(evidence,query).length,1)
    assert.equal(filterDialogue(evidence,'private').length,0)
    assert.deepEqual(Array.from(workerLine(evidence[0],1)),[1,null,'Robin','Finch','ic','Across the bay'])
    const dated=intelligenceEvidence([{...row,utc_ms:1700000000123}],new Set(['a']))
    assert.deepEqual(Array.from(workerLine(dated[0],1)),[1,1700000000123,'Robin','Finch','ic','Across the bay'])
})
