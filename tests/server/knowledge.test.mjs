import assert from 'node:assert/strict'
import test from 'node:test'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const script=readFileSync(new URL('../../crates/quill_server/web/knowledge.js',import.meta.url),'utf8')
const {storyTimeline,storyEdges,storyRange}=runInNewContext(script+'\n;({storyTimeline,storyEdges,storyRange})')

test('Timeline uses story dates and leaves undated entries last in both directions',()=>{
    const items=[{id:1,changed_at:'2020-01-01'},{id:2,event_date:'2000-12-01'},{id:3,event_date:'2000-02-29',event_end:'2000-03-01'},{id:4}]
    assert.deepEqual(Array.from(storyTimeline(items,false),i=>i.id),[3,2,1,4])
    assert.deepEqual(Array.from(storyTimeline(items,true),i=>i.id),[2,3,1,4])
    assert.deepEqual(items.map(i=>i.id),[1,2,3,4])
    assert.equal(storyRange(items[2]),'2000-02-29 – 2000-03-01')
    assert.equal(storyRange(items[0]),'')
})

test('Graph uses only visible endpoints and matches an exact source line within a session',()=>{
    const focus={id:1,related:[1,3,4],session:5,line:7}
    const entries=[focus,{id:2,related:[1],session:5,line:7},{id:3,session:9,line:7},{id:5}]
    const links=storyEdges(entries,focus)
    assert.deepEqual(Array.from(links.outgoing,i=>i.id),[3])
    assert.deepEqual(Array.from(links.incoming,i=>i.id),[2])
    assert.deepEqual(Array.from(links.evidence,i=>i.id),[2])
    assert.equal(storyEdges(entries,entries[3]).evidence.length,0)
    assert.equal(storyEdges([focus],focus).outgoing.length,0)
})

test('Campaign view resets when the signed-in account or campaign changes',()=>{
    const context={scope:'campaign1',accountNumber:1}
    const state=runInNewContext('const materialsPath=()=>scope;'+script+'\n;campaignViewState',context)
    state().mode='timeline'
    assert.equal(state().mode,'timeline')
    context.accountNumber++
    assert.equal(state().mode,'journal')
    state().mode='board'
    context.scope='campaign2'
    assert.equal(state().mode,'journal')
})

test('A visible neighbour can combine reciprocal links and a secondary citation',()=>{
    const {graphNeighbours,graphPositions}=runInNewContext(script+'\n;({graphNeighbours,graphPositions})')
    const focus={id:1,related:[2,3],session:5,line:1,citations:[{line:4}]}
    const other={id:2,related:[1],session:5,line:7,citations:[{line:4}]}
    const nodes=graphNeighbours([focus,other],focus)
    assert.equal(nodes.length,1)
    assert.ok(nodes[0].incoming&&nodes[0].outgoing&&nodes[0].evidence)
    assert.equal(graphNeighbours([focus],focus).length,0)
    for(let i=0;i<=8;i++)assert.equal(new Set(graphPositions(i).map(p=>p.join(','))).size,i)
})
