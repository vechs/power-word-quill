// Exercise the actual editor bundle on a fresh, isolated origin.
import {createServer} from 'node:http'
import {readFile,mkdir} from 'node:fs/promises'
import {once} from 'node:events'
import {join} from 'node:path'
import assert from 'node:assert/strict'
import {withBrowser} from '../studio/browser.mjs'
import {files,bundle} from './harness.mjs'

const out=process.argv[2]||'dist/editor-review'
await mkdir(out,{recursive:true})
files.set('', ['text/html',await readFile(new URL('index.html',bundle))])
const server=createServer((req,res)=>{
    const asset=files.get(req.url.slice(1))
    if(!asset||req.method!=='GET')return res.writeHead(404).end()
    res.writeHead(200,{'Content-Type':asset[0]}).end(asset[1])
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const feed=['The lighthouse goes dark.','We should investigate the old pier.','Can I roll perception?','It is a DC fifteen check.'].map((text,i)=>JSON.stringify({
    type:'speech',seq:i+1,start_ms:4000*i,speaker:['Robin','Alex','Sam','Robin'][i],
    tag:['narration','ic','ooc','rules'][i],text
})).join('\n')+'\n'
try{
    for(const width of [1360,390]){
        await withBrowser('http://127.0.0.1:'+server.address().port+'/',async({wait,evaluate,call,capture})=>{
            await call('Emulation.setDeviceMetricsOverride',{width,height:860,deviceScaleFactor:1,mobile:false})
            const snap=async name=>{
                await evaluate('document.fonts.ready.then(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true)))))')
                await capture(join(out,name+'-'+width+'.png'))
                assert.ok(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
            }
            await wait('!document.querySelector("#open").disabled')
            await snap('empty')
            await evaluate(`(()=>{const files=new DataTransfer();files.items.add(new File([${JSON.stringify(feed)}],'harbour.jsonl'));const s=document.querySelector('#session');s.files=files.files;s.dispatchEvent(new Event('change'))})()`)
            await wait('!document.querySelector("#readable").disabled')
            await snap('transcript')
            await evaluate('if(!document.querySelector("#readable").checked)document.querySelector("#readable").click()')
            await wait('document.querySelector("#result-1")')
            await snap('accessible')
            await evaluate('document.querySelector("#result-1 button:last-child").click()')
            await wait('document.querySelector("#entry")?.open')
            await snap('edit')
        })
    }
}finally{server.close();server.closeAllConnections()}
