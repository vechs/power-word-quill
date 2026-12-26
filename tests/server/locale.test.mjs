import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import assert from 'node:assert/strict'
import {runInNewContext} from 'node:vm'

const asset=name=>readFileSync(new URL('../../crates/quill_server/web/'+name,import.meta.url),'utf8')
const messages=JSON.parse(asset('messages.json'))
const source='const pwqMessages = '+asset('messages.json')+';\n'+asset('app.js')
function start(languages){
    const nodes=new Map()
    const create=tag=>({tag,children:[],append(...parts){this.children.push(...parts)},
        hasAttribute(key){return Object.hasOwn(this,key)},setAttribute(key,value){this[key]=value}})
    const createId=id=>{
        if(!nodes.has(id))nodes.set(id,create('div'))
        return nodes.get(id)
    }
    const shell=Array.from(asset('index.html').matchAll(/data-message="([^"]+)"/g),([,message])=>{
        const node=createId(message)
        node.dataset={message}
        if(message==='Find a session'){node.placeholder='';node['aria-label']=''}
        return node
    })
    const document={documentElement:{},getElementById:createId,createElement:create,querySelectorAll:()=>shell}
    const api=runInNewContext(source+'\n;({tr,el,transcript})',{
        document,navigator:{languages},sessionStorage:{getItem:()=>null},fetch:async()=>({ok:false})
    })
    return {document,nodes,...api}
}

test('respect the first supported browser language, including regional forms',()=>{
    for(const [codes,expected] of [[['pt','fr-CA','en'],'fr'],[['zh-Hans'],'zh-CN'],[['de-AT'],'de'],
        [['en-NZ','ko'],'en'],[['__proto__','zz'],'en'],[[],'en']]){
        assert.equal(start(codes).document.documentElement.lang,expected)
    }
})
test('translate form labels and accessible names only, never campaign content',()=>{
    for(const [code,language] of Object.entries(messages)){
        const {tr,el,nodes}=start([code])
        assert.equal(nodes.get('Your campaign library').textContent,language['Your campaign library'])
        assert.equal(nodes.get('Find a session')['aria-label'],language['Find a session'])
        assert.equal(nodes.get('Find a session').placeholder,language['Find a session'])
        assert.equal(tr('Edit'),language.Edit)
        assert.equal(tr('constructor'),'constructor')
        assert.equal(el('p','Sign out').textContent,'Sign out')
        assert.equal(tr('Not in the small bundle'),'Not in the small bundle')
    }
})

test('localised labels retain all formatting placeholders',()=>{
    const variables=text=>text.match(/{\w+}/g)?.sort()??[]
    for(const [code,labels] of Object.entries(messages)){
        for(const [key,label] of Object.entries(labels)){
            assert.ok(label.trim(),code+' blank '+key)
            assert.deepEqual(variables(label),variables(key),code+' placeholders in '+key)
        }
    }
})
