// Run with node tests/studio/notebook-host.mjs. Exercise real browser storage
// in a disposable profile without booting the server or touching a live account.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'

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
    const browsers=process.argv.includes('--firefox')?[withBrowser,withFirefox]:[withBrowser]
    for(const launch of browsers)await launch(url,async ({evaluate,visit})=>{
        const run=expression=>evaluate(`(async()=>{
            const {notebookEffect}=await import('/notebook-host.js')
            const effect=async e=>{
                const replies=[]
                await notebookEffect(e,(tag,value)=>replies.push([tag,value]))
                return replies
            }
            return ${expression}
        })()`)
        const effect=e=>run(`effect(${JSON.stringify(e)})`)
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

        // A fresh document must read the same upload bytes.
        await visit(url+'?reopen')
        assert.deepEqual(await read(),[first])

        // Only one concurrent edit based on revision 1 may commit.
        const writes=['Beacon','Bell'].map(title=>local({id,base:1,item:{...first,version:2,title}}))
        const replies=await run(`Promise.all(${JSON.stringify(writes)}.map(effect))`)
        const tags=replies.map(r=>r[0][0])
        assert.deepEqual([...tags].sort(),['n:error','result'])
        const winner=writes[tags.indexOf('result')].change.item
        assert.equal((await effect(local({id,base:1})))[0][0],'n:error')
        assert.deepEqual(await read(),[winner])
        // Two reviews open independent IndexedDB connections. A simulated
        // reload after the server accepts a write but before a receipt lands
        // must retain only the destination which won the local reservation.
        const links=['west','east'].map(server=>local({id,base:2,item:{...winner,version:3,
            only_me:{scope,local:id,author:first.author,server,version:0,pending:true}}}))
        const attempts=await run(`Promise.all(${JSON.stringify(links)}.map(effect))`)
        const results=attempts.map(r=>r[0][0])
        assert.deepEqual([...results].sort(),['n:error','result'])
        await visit(url)
        assert.deepEqual(await read(),[links[results.indexOf('result')].change.item])
        assert.equal((await effect(local({id,base:2})))[0][0],'n:error')
        assert.equal((await effect(local({id,base:3})))[0][0],'result')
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
    for(const launch of browsers){
        await launch(url,async ({evaluate})=>{
            const safe=await evaluate(`(async()=>{
                const {handoutReceipt,notebookEffect}=await import('/notebook-host.js')
                const code='b'.repeat(64)
                const response={id:'test',expires:'2027-01-01T14:00:00Z',version:7,code}
                const receipt=handoutReceipt(response)
                if(!receipt || JSON.stringify(receipt).includes(code))return false
                const replies=[],writes=[]
                document.body.dataset.base='/tools/pwq'
                Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>writes.push(text)}})
                const copy=link=>notebookEffect({kind:'n:copy-handout',link,tag:'receipt'},
                    (tag,status)=>replies.push([tag,status]))
                await copy('wrong')
                await copy('test')
                await copy('test')
                handoutReceipt(response)
                navigator.clipboard.writeText=async()=>{throw Error(code)}
                await copy('test')
                return writes.length===1 && writes[0]===location.origin+'/tools/pwq/handout#'+code
                    && JSON.stringify(replies)===JSON.stringify(['failed','ok','failed','failed'].map(v=>['receipt',v]))
                    && !location.href.includes(code) && !document.body.textContent.includes(code)
                    && !JSON.stringify([history.state,sessionStorage,localStorage]).includes(code)
            })()`)
            assert.ok(safe)
        })
    }
    console.log('Public handout clipboard isolation and failure checks passed.')
    console.log('Notebook browser storage, attachment, preference and lease checks passed.')
} finally {
    host.close()
}
