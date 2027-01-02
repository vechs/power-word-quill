// Only the static catalogue is available to this synthetic browser.
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {mkdir,readFile} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'

const files=new Map()
for(const [name,type] of Object.entries({'index.html':'text/html','index.json':'application/json',
    'library.js':'text/javascript','library.css':'text/css','quill.svg':'image/svg+xml'})){
    files.set('/plugins/'+name,{type,body:await readFile('site/plugins/'+name)})
}
const server=createServer(({url},res)=>{
    const file=files.get(url)
    if(!file)return res.writeHead(404).end()
    res.writeHead(200,{'Content-Type':file.type}).end(file.body)
})
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
try{
    const url='http://127.0.0.1:'+server.address().port+'/plugins/index.html'
    await mkdir('dist/review',{recursive:true})
    for(const browser of [withBrowser,...(process.argv.includes('--firefox')?[withFirefox]:[])]){
        await browser(url,async({evaluate,wait,capture,call})=>{
            await wait('document.querySelector(".bar")?.hidden===false')
            const count=async()=>evaluate('document.querySelectorAll("article:not([hidden])").length')
            const total=await count()
            assert(total>1)
            if(browser===withBrowser)for(const width of [1360,390,320]){
                await call('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:width<500})
                await wait('innerWidth==='+width)
                assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
                await capture('dist/review/library-'+width+'.png')
            }
            await evaluate('document.querySelector("button:last-child").click()')
            const community=await count()
            assert(community>0 && community<total)
            await evaluate('document.querySelector("button:first-child").click()')
            await evaluate('(()=>{const q=document.querySelector("input");q.value="checklist";q.dispatchEvent(new Event("input"))})()')
            assert(await count()>0 && await count()<total)
            await evaluate('document.querySelector("article:not([hidden]) summary").click()')
            assert(await evaluate('document.querySelector("details[open]").innerText.includes("Install")'))
        })
    }
    console.log('Plugin catalogue search, filters, install instructions and layouts passed')
}finally{server.close()}
