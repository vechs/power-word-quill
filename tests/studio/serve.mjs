import {createServer} from 'node:http'
import {readFile} from 'node:fs/promises'
import {once} from 'node:events'

export async function serve(demoOrigin, variant = 'studio', extraEntries = 0) {
    const files = new Map()
    const types={html:'text/html',js:'text/javascript',css:'text/css',json:'application/json',svg:'image/svg+xml',wasm:'application/wasm'}
    for (const name of ['index.html','studio.js','studio.css','power-word-quill.svg','lantern-coast.json','quill_studio.js','quill_studio_bg.wasm']){
        files.set('/'+name,[types[name.split('.').at(-1)],await readFile(new URL('../../dist/'+variant+'/'+name,import.meta.url))])
    }
    if (extraEntries) {
        const [mime,data]=files.get('/lantern-coast.json')
        const snapshot=JSON.parse(data)
        for(let i=0;i<extraEntries;i++)snapshot.items.push({
            id:'extra-'+i,title:'Passage '+i,text:'A lantern shines across the bay. '.repeat(8),
            kind:'knowledge',status:'confirmed',event_date:'2026-11-01'
        })
        files.set('/lantern-coast.json',[mime,Buffer.from(JSON.stringify(snapshot))])
    }
    const server = createServer(async (req,res)=>{
        if(demoOrigin && req.url==='/demo/api/v1/native/snapshot' && req.method==='POST'){
            // Only the fixed public tour route on the child server. No forwarded headers or request data.
            try {
                const response=await fetch(demoOrigin+req.url,{method:'POST',redirect:'error',
                    headers:{'Content-Type':'application/json'},body:JSON.stringify({username:'demo',password:'demo'})})
                return res.writeHead(response.status,{'Content-Type':'application/json'}).end(Buffer.from(await response.arrayBuffer()))
            } catch {return res.writeHead(502).end()}
        }
        const file = files.get(req.url.split('?')[0])
        if(!file || req.method!=='GET')return res.writeHead(404).end()
        res.writeHead(200,{'Content-Type':file[0]}).end(file[1])
    })
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    return {url:'http://127.0.0.1:'+server.address().port+'/index.html',close:()=>server.close()}
}
