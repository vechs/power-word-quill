// Exercise the server's actual discussion controller with synthetic HTTP responses.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const source=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')

class Element {
    children=[]
    attributes={}
    value=''
    constructor(tag){this.tag=tag}
    append(...items){this.children.push(...items)}
    replaceChildren(...items){this.children=items}
    showModal(){this.open=true}
    setAttribute(key,value){this.attributes[key]=value}
    focus(){this.focused=true}
    find(match){
        if(match(this))return this
        for(const child of this.children){
            const found=child.find(match)
            if(found)return found
        }
    }
}

function fixture(role='player',seq=1){
    const nodes={}
    const requests=[],pages=[]
    let fail=false
    const $=id=>nodes[id]??=new Element(id)
    const context={
        document:{getElementById:$,createElement:tag=>new Element(tag),createElementNS:(_,tag)=>new Element(tag)},
        sessionStorage:{getItem:()=>null},
        fetch:()=>Promise.resolve({ok:false}),
        crypto:{randomUUID},TextEncoder,role,
        handler:async(path,method='GET',body)=>{
            if(method==='PUT'){
                requests.push({path,body})
                if(fail)throw Error('Connection lost')
                return {ok:true,version:3}
            }
            if(path.endsWith('/members?campaign_id=ferry'))return [{user_id:'reader',name:'Robin'}]
            pages.push(path)
            return {
                comments:[{id:'first',author:'reader',text:'<script>inert</script>',seq,unread:true,mentioned:true,
                    created_at:'2026-01-01T00:00:00Z'}],
                more:false,total:seq,reactions:[{emoji:'👍',mine:true,count:2}]
            }
        }
    }
    const api=runInNewContext(source+`
        workspace={id:'workspace',role}
        selected={campaign_id:'ferry'}
        request=handler
        ;({open:target=>openDiscussion(materialsPath(),{id:'map',version:3,title:'Map',visibility:'campaign'},target),
            refresh:()=>discussion.refresh(),stale:()=>discussion.stale(),audienceChanged,commentPage})
    `,context)
    const form=$('draft')
    return {...api,requests,pages,$,form,fail:value=>{fail=value},
        submit:()=>form.onsubmit({preventDefault(){}}),
        find:label=>form.find(n=>n.textContent===label)}
}

test('a reply draft survives refresh and retries reuse the operation id',async()=>{
    const f=fixture()
    await f.open()
    assert.equal(f.find('<script>inert</script>').tag,'p')
    await f.find('Reply').onclick()
    const field=f.form.find(n=>n.tag==='textarea')
    field.value='Follow the trail.'
    await f.refresh()
    assert.equal(field.value,'Follow the trail.')
    assert.ok(f.find('Replying to #1'))
    f.fail(true)
    await f.submit()
    assert.equal(field.value,'Follow the trail.')
    f.fail(false)
    await f.submit()
    assert.equal(f.requests.length,2)
    assert.deepEqual(f.requests[0],f.requests[1])
    assert.match(f.requests[0].path,/materials\/map\/discussion\/comments\/[\w-]+$/)
    assert.equal(f.requests[0].body.reply_to,'first')
    assert.equal(f.requests[0].body.base,3)
    assert.equal(field.value,'')
})

test('reaction removal sends an explicit state and stale revisions block further writes',async()=>{
    const f=fixture()
    await f.open()
    assert.equal(f.find('👍 2').attributes['aria-pressed'],'true')
    await f.find('👍 2').onclick()
    assert.equal(f.requests[0].body.active,false)
    const field=f.form.find(n=>n.tag==='textarea')
    field.value='Draft'
    f.stale()
    await f.submit()
    assert.equal(f.requests.length,1)
    assert.equal(field.value,'Draft')
    assert.equal(f.find('Reply'),undefined)
})

test('a viewer sees the thread without a composer',async()=>{
    const f=fixture('viewer')
    await f.open()
    assert.equal(f.find('👍 2').disabled,true)
    assert.equal(f.find('Reply'),undefined)
    assert.equal(f.form.find(n=>n.tag==='textarea'),undefined)
    await f.submit()
    assert.equal(f.requests.length,0)
})

test('page boundaries and audience changes are independent of recipient order',()=>{
    const f=fixture()
    assert.deepEqual([0,1,49,50,51,100,101].map(f.commentPage),[0,0,0,0,50,50,100])
    const item={visibility:'selected',recipients:['a','b']}
    assert.equal(f.audienceChanged(item,'selected',['b','a']),false)
    assert.equal(f.audienceChanged(item,'selected',['b','c']),true)
    assert.equal(f.audienceChanged(item,'campaign',[]),true)
})

test('Notebook renders inert formatted text, lists and callouts',()=>{
    const {noteProse}=runInNewContext(source+';({noteProse})',{
        document:{getElementById:()=>({}),createElement:tag=>new Element(tag),createElementNS:(_,tag)=>new Element(tag)},
        sessionStorage:{getItem:()=>null},
        fetch:()=>Promise.resolve({ok:false})
    })
    const body=noteProse('## Ferry\n> **Tonight** at *dusk*\n- <script>\n- Tide chart')
    assert.deepEqual(body.children.map(n=>n.tag),['h2','blockquote','ul'])
    const quote=body.children[1].children
    assert.equal(quote.find(n=>n.tag==='strong').textContent,'Tonight')
    assert.equal(quote.find(n=>n.tag==='em').textContent,'dusk')
    assert.equal(body.children[2].children.length,2)
    assert.equal(body.children[2].children[0].children[0],'<script>')
})

test('a peer proposal sends only changed title and text pinned to the reviewed version',()=>{
    const context={document:{getElementById:()=>new Element('div')},sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false})}
    const patch=runInNewContext(source+'\n;proposalPatch',context)
    const original={version:3,title:'Old',text:'Kept',secrets:[{text:'Hidden'}],visibility:'campaign'}
    assert.deepEqual(JSON.parse(JSON.stringify(patch(original,'New','Kept'))),{base:3,action:'propose',title:'New'})
    assert.deepEqual(JSON.parse(JSON.stringify(patch(original,'Old','Changed'))),{base:3,action:'propose',text:'Changed'})
})


test('follow and read-through target only the selected discussion and comment',async()=>{
    const f=fixture('viewer',101)
    await f.open({id:'first',seq:101})
    assert.match(f.pages[0],/base=3&after=100$/)
    assert.ok(f.form.find(n=>n.tag==='article').focused)
    assert.ok(f.find('@You'))
    await f.find('Follow discussion').onclick()
    await f.find('Mark read through #101').onclick()
    assert.match(f.requests[0].path,/materials.map.discussion.preferences$/)
    assert.equal(f.requests[0].body.following,true)
    assert.equal(f.requests[1].body.through,'first')
    assert.equal(f.requests[1].body.base,3)
    await f.open({id:'unrelated',seq:101})
    assert.equal(f.form.find(n=>n.tag==='article'),undefined)
    assert.match(f.$('problem').textContent,/no longer available/)
})

test('mention survives a reload and failed retry and clears on success',async()=>{
    const f=fixture()
    await f.open()
    const mention=f.form.find(n=>n.tag==='select')
    assert.equal(f.find('@Robin').value,'reader')
    mention.value='reader'
    mention.onchange()
    f.form.find(n=>n.tag==='textarea').value='Look here'
    await f.refresh()
    f.fail(true)
    await f.submit()
    assert.equal(mention.value,'reader')
    f.fail(false)
    await f.submit()
    assert.equal(f.requests[0].body.mention,'reader')
    assert.deepEqual(f.requests[0],f.requests[1])
    assert.equal(mention.value,'')
})

test('review marks exact changes with inert text, preserving delimiters and repeated words',()=>{
    const compare=runInNewContext(source+'\n;compareWords',{
        document:{getElementById:()=>({}),createElement:tag=>new Element(tag),createElementNS:(_,tag)=>new Element(tag)},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false})
    })
    const plain=p=>p.children.filter(x=>typeof x==='string').join('')
    const full=p=>p.children.map(x=>typeof x==='string'?x:x.textContent).join('')
    for(const [old,next] of [
        ['a b','a c b'],['a c b','a b'],['','船 🎏'],['a\n b a b','b a b a '],
        ['One <script>\nthree 4','One 🌺\nthree 5'],['a '.repeat(300),'b '.repeat(300)],
        [' '.repeat(900000),' '.repeat(899999)]
    ]){
        const [a,b]=compare(old,next)
        assert.equal(full(a),old)
        assert.equal(full(b),next)
        assert.equal(plain(a),plain(b))
        assert.ok(a.children.every(x=>typeof x==='string'||x.tag==='del'))
        assert.ok(b.children.every(x=>typeof x==='string'||x.tag==='ins'))
    }
    const [a,b]=compare('one two three four','five two six four')
    assert.equal(plain(a),'two four')
    assert.equal(plain(b),'two four')
})
