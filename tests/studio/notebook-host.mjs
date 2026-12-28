// Run with node tests/studio/notebook-host.mjs. Exercise real browser storage
// in a disposable profile without booting the server or touching a live account.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {withBrowser} from './browser.mjs'

const moduleBytes=await readFile(new URL('../../crates/quill_studio/site/notebook-host.js',import.meta.url))
const host=createServer((req,res)=>{
    if(req.url==='/notebook-host.js')return res.writeHead(200,{'Content-Type':'text/javascript'}).end(moduleBytes)
    if(req.url==='/' || req.url==='/?reopen')return res.writeHead(200,{'Content-Type':'text/html'}).end('<!DOCTYPE html><body></body>')
    res.writeHead(404).end()
})
host.listen(0,'127.0.0.1')
await once(host,'listening')

try {
    const url='http://127.0.0.1:'+host.address().port+'/'
    await withBrowser(url,async ({evaluate,visit})=>{
        const boot=async()=>evaluate(`(async()=>{
            const {notebookEffect}=await import('/notebook-host.js')
            globalThis.effect=async e=>{
                const replies=[]
                await notebookEffect(e,(tag,value)=>replies.push([tag,value]))
                return replies
            }
        })()`)
        await boot()
        const effect=e=>evaluate(`effect(${JSON.stringify(e)})`)
        const scope=JSON.stringify(['reader','studio','coast'])
        const local=(change=null,key=scope)=>({kind:'n:local',scope:key,change,tag:'result'})
        async function read(key){
            const [[tag,data]]=await effect(local(null,key))
            assert.equal(tag,'result')
            return JSON.parse(data)
        }
        const id='harbour'
        const png='iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVQYV2NgYAAAAAMAASsJTYQAAAAASUVORK5CYII='
        const first={id,version:1,local:true,author:'reader',title:'Harbour',png,images:[{id:'chart',alt:'Tides',png}]}
        const create=local({id,base:0,item:first})
        assert.deepEqual(await read(),[])
        assert.deepEqual(await effect(create),[['result','[]']])
        assert.equal((await effect(create))[0][0],'n:error')
        for(const key of [['other','studio','coast'],['reader','other','coast'],['reader','studio','other']]){
            assert.deepEqual(await read(JSON.stringify(key)),[])
        }
        assert.deepEqual(await effect({kind:'n:chord'}),[])
        await effect({kind:'n:chord',shift:true})

        // A fresh document must read the same upload bytes and chord setting.
        await visit(url+'?reopen')
        await boot()
        assert.deepEqual(await read(),[first])
        assert.deepEqual(await effect({kind:'n:chord'}),[['n:thread:shift:shift','']])
        await effect({kind:'n:chord',shift:false})
        assert.deepEqual(await effect({kind:'n:chord'}),[])

        // Only one concurrent edit based on revision 1 may commit.
        const writes=['Beacon','Bell'].map(title=>local({id,base:1,item:{...first,version:2,title}}))
        const replies=await evaluate(`Promise.all(${JSON.stringify(writes)}.map(effect))`)
        const tags=replies.map(r=>r[0][0])
        assert.deepEqual([...tags].sort(),['n:error','result'])
        const winner=writes[tags.indexOf('result')].change.item
        assert.equal((await effect(local({id,base:1})))[0][0],'n:error')
        assert.deepEqual(await read(),[winner])
        assert.equal((await effect(local({id,base:2})))[0][0],'result')
        assert.deepEqual(await read(),[])

        // Replacing or closing a review must disarm the old visibility listener.
        const events=await evaluate(`(async()=>{
            const {notebookEffect}=await import('/notebook-host.js')
            const log=[]
            const lease=lease=>notebookEffect({kind:'n:lease',lease},action=>log.push(action))
            Object.defineProperty(document,'hidden',{value:false,configurable:true})
            await lease('initial')
            await lease('next')
            Object.defineProperty(document,'hidden',{value:true,configurable:true})
            document.dispatchEvent(new Event('visibilitychange'))
            await lease()
            document.dispatchEvent(new Event('visibilitychange'))
            return log
        })()`)
        assert.deepEqual(events,['n:review:leave:next'])
    })
    console.log('Notebook browser storage, attachment, preference and lease checks passed.')
} finally {
    host.close()
}
