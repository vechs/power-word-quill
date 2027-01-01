import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const app=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')
const node = () => ({
    children:[],
    setAttribute(name,value){this[name]=value},
    append(...children){this.children.push(...children)},
    replaceChildren(...children){this.children=children},
    close(){this.closed=true}
})
const controller = code => runInNewContext(app+code,{
    document:{getElementById:()=>node(),createElement:node},
    sessionStorage:{getItem:()=>null},
    fetch:()=>Promise.resolve({ok:false})
})
const plain = value => JSON.parse(JSON.stringify(value))

test('browser invitations and member changes offer only non-owner roles',()=>{
    assert.deepEqual(plain(controller('\n;memberRoles')),['viewer','player','editor'])
})

test('browser tabs preserve reading without device copy or audio access',()=>{
    const views=controller('\n;sessionViews')
    assert.deepEqual(plain(views(undefined,true)),['Transcript','Materials','Audio','Jobs'])
    assert.deepEqual(plain(views({copy:false},true)),['Transcript','Materials','Audio'])
    assert.deepEqual(plain(views({transcript:false,audio:false},false)),['Materials'])
    assert.deepEqual(plain(views({audio:false,edit:false},true)),['Transcript','Materials'])
})

test('access form preserves empty selections, exact tracks and version across edits',()=>{
    const fields=controller('\n;accessFields')
    const panel=node()
    const policy={revision:'rev',sessions:[],tracks:['microphone'],transcript:true,audio:true,copy:true,edit:true,publish:true}
    const member={role:'editor',policy}
    const value=fields(panel,member,[{id:'first',name:'One',tracks:['microphone','speaker']}])
    assert.deepEqual(plain(value()),{role:'editor',...policy})
    const [sessions,,,tracks,copy]=panel.children
    sessions.children[2].children[0].children[0].checked=true
    tracks.children[1].children[0].checked=true
    copy.children[0].checked=false
    copy.children[0].onchange()
    assert.deepEqual(plain(value()),{role:'editor',...policy,sessions:['first'],tracks:null,copy:false,publish:false})
})

test('changing permissions clears the old page, editor and audio before rendering',async()=>{
    const result=await controller(`
        workspace={id:'work',role:'editor'}
        selected={id:'a/b',campaign_id:'a',revision:'1'}
        const calls=[]
        renderSessions=()=>{}
        stopAudio=()=>calls.push('stop')
        draw=()=>calls.push('draw')
        document.getElementById=id=>({close:()=>calls.push('close'),replaceChildren:()=>calls.push('empty')})
        request=async path=>{
            calls.push(path)
            return {sessions:[{...selected,access:{revision:'policy',transcript:false}}]}
        }
        ;refresh().then(()=>calls)
    `)
    assert.deepEqual(plain(result),['/workspaces/work/catalog?view=true','close','empty','stop','draw'])
})

test('Notebook-only catalogue never opens a session or requests transcript data',async()=>{
    const result=await controller(`
        workspace={id:'work',role:'viewer'}
        const calls=[]
        renderSessions=()=>{}
        materials=async(page,data)=>calls.push([tab,data.campaign_id,data.lines.length])
        document.getElementById=id=>({querySelector:()=>null,replaceChildren(){}})
        const make=document.createElement
        document.createElement=()=>({...make(),querySelector:()=>null})
        request=async path=>{
            calls.push(path)
            return {sessions:[],notebooks:[{campaign_id:'a',campaign:'Test',revision:'1'}]}
        }
        ;refresh().then(()=>calls)
    `)
    assert.deepEqual(plain(result),['/workspaces/work/catalog?view=true',['Materials','a',0]])
})

test('campaign filtering searches beyond the first fifty groups',()=>{
    const count=controller(`
        workspace={id:'work',role:'owner'}
        catalog={sessions:Array.from({length:201},(_,i)=>({
            campaign_id:String(i),campaign:'Tale '+i,id:'notebook/'+i,name:'Notebook'
        }))}
        const nav=document.createElement('div'),filter={value:''}
        document.getElementById=id=>id==='filter'?filter:nav
        renderSessions()
        const first=nav.children.length
        filter.value='Tale 200'
        renderSessions()
        ;[first,nav.children[1].textContent,nav.children.length]
    `)
    assert.deepEqual(plain(count),[102,'Tale 200',3])
})

test('first session keeps a notebook reader in the same campaign',async()=>{
    const result=await controller(`
        workspace={id:'work',role:'player'}
        selected={id:'notebook/b',campaign_id:'b',notebook:true}
        tab='Materials'
        renderSessions=()=>{}
        draw=async()=>{}
        request=async()=>({sessions:[{id:'a/1',campaign_id:'a'},{id:'b/1',campaign_id:'b'}]})
        ;refresh().then(()=>[tab,selected.id])
    `)
    assert.deepEqual(plain(result),['Materials','b/1'])
})
