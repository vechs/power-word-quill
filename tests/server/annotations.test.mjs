import assert from 'node:assert/strict'
import test from 'node:test'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const script=readFileSync(new URL('../../crates/quill_server/web/annotations.js',import.meta.url),'utf8')
const lines=[{id:'departure',time:'23:55'},{id:'arrival',time:'00:03'}]

test('Markers follow transcript order across midnight without showing unknown line IDs',()=>{
    const ordered=runInNewContext(script+'\n;orderedAnnotations')
    const rows=[{line:'arrival'},{line:'other'},{line:'departure'}]
    assert.deepEqual(ordered(lines,rows),[rows[2],rows[0]])
    assert.equal(rows[0].line,'arrival')
})

function harness(){
    const nodes=[]
    const el=(tag,text,cls)=>{
        const node={tag,textContent:text,className:cls,children:[],dataset:{},append(...children){this.children.push(...children)},
            replaceChildren(...children){this.children=children},setAttribute(){}}
        nodes.push(node)
        return node
    }
    const page={querySelectorAll(){return nodes.filter(n=>n.dataset.markerLine)}}
    const search={after(){}}
    const requests=[]
    const jumps=[]
    const context={accountNumber:1,generation:1,selected:{},sessionPath:()=>'/test',tab:'Transcript',tr:s=>s,el,
        block:(parent,style)=>{const n=el('div',null,style);parent.append(n);return n},
        actionIcon:(_,label,run)=>Object.assign(el('button',label),{run}),
        button:(label,run)=>Object.assign(el('button',label),{run}),
        request:()=>new Promise(resolve=>requests.push(resolve)),draw:id=>jumps.push(id),report:error=>{throw error}}
    runInNewContext(script+'\n;sessionAnnotations',context)(page,search,{lines,version:4},'/test')
    return {context,page,nodes,requests,jumps}
}
const flush=()=>new Promise(resolve=>setImmediate(resolve))
test('Review jump targets the precise source and the next response drops old rows',async()=>{
    const {page,nodes,requests,jumps}=harness()
    requests[0]({version:4,annotations:[{kind:'flag',line:'arrival',title:'Check spelling'}]})
    await flush()
    const queue=nodes.filter(n=>n.className==='marker-list')[1]
    queue.children[1].children[0].run()
    assert.deepEqual(jumps,['arrival'])
    const refreshing=page.refreshAnnotations()
    requests[1]({version:4,annotations:[]})
    await refreshing
    assert.ok(!JSON.stringify(queue).includes('Check spelling'))
})
test('Late session data cannot populate a different account',async()=>{
    const {context,nodes,requests}=harness()
    context.accountNumber++
    requests[0]({version:4,annotations:[{kind:'scene',line:'arrival',title:'Old title'}]})
    await flush()
    assert.ok(!JSON.stringify(nodes).includes('Old title'))
})
