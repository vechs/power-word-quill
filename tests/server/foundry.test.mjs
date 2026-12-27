import assert from 'node:assert/strict'
import test from 'node:test'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const script=readFileSync(new URL('../../crates/quill_server/web/foundry.js',import.meta.url),'utf8')
const {sharedEvents,eventResult}=runInNewContext(script+'\n;({sharedEvents,eventResult})',{tr:key=>key})

test('Only current, visible Knowledge titles accompany an exact event citation',()=>{
    const data={id:'voyage',version:6,lines:[
        {id:'1',source:'Foundry',text:'Played',event_details:{kind:'check',total:26,d20:11,private:'omit'}},
        {id:'2',foundry:true,text:'Legacy event'},
        {id:'3',speaker:'Voice',text:'Unrelated'}]}
    const item={kind:'knowledge',session:data.id,line:'1',source_version:6,title:'Meeting',id:'story'}
    const materials=[{...item,text:'Secret body'},{...item,kind:'note',title:'Note'},
        {...item,source_version:5,title:'Outdated'},{...item,session:'other',title:'Same ID elsewhere'},
        {...item,line:'3',title:'Speech'}]
    const events=sharedEvents(data,materials,true)
    assert.equal(events.length,2)
    assert.equal(events[0].result,'11 + 15 = 26')
    assert.equal(events[0].kind,'Check')
    assert.equal(events[1].kind,'Foundry event')
    assert.deepEqual(JSON.parse(JSON.stringify(events[0].links)),[{id:'story',title:'Meeting'}])
    assert.doesNotMatch(JSON.stringify(events),/omit|Secret body|Unrelated/)
    assert.equal(sharedEvents(data,materials,false)[0].links.length,0)
})

test('Dice show the kept values and adjustment without deriving a natural face from a total',()=>{
    assert.equal(eventResult({total:43}),'43')
    assert.equal(eventResult({total:43,d20:0}),'43')
    assert.equal(eventResult({total:43,d20:21}),'43')
    assert.equal(eventResult({total:7,d20:10}),'10 − 3 = 7')
    assert.equal(eventResult({d20:11}),'')
    assert.equal(eventResult({total:17,dice:{faces:[
        {value:6,sides:6,state:'kept'}, {value:3,sides:6,state:'rerolled'},
        {value:5,sides:6,state:'kept'}, {value:1,sides:6,state:'dropped'}]}}),'6 + 5 + 6 = 17')
})
