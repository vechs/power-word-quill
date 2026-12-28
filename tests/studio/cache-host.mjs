// Developer-only loopback host for repeatable delivery tests. Precompress before timing.
// No directories, proxies or filesystem paths are exposed to the browser.
import {createHash} from 'node:crypto'
import {once} from 'node:events'
import {readFile} from 'node:fs/promises'
import {createServer} from 'node:http'
import {brotliCompressSync, constants} from 'node:zlib'

function encode(body) {
    return brotliCompressSync(body,{params:{[constants.BROTLI_PARAM_QUALITY]:6}})
}
const mime = {
    html:'text/html', js:'text/javascript', css:'text/css', wasm:'application/wasm',
    json:'application/json', svg:'image/svg+xml', png:'image/png'
}
const digest = data => createHash('sha256').update(data).digest('hex').slice(0,24)

export async function cacheHost(origin, variant='studio-oz') {
    if (!['studio','studio-small','studio-oz','portal'].includes(variant)) throw Error('Unknown build')
    const files = new Map()
    const requests = []
    function register(name, data, policy='immutable') {
        const type = name.split('.').at(-1)
        const body = Buffer.from(data)
        const path = policy==='immutable' ? '/assets/'+digest(body)+'/'+name : '/'+name
        files.set(path,{policy,body,compressed:type==='png'?body:encode(body),type})
        return path
    }
    const local = name => readFile(new URL('../../dist/'+variant+'/'+name,import.meta.url))
    const demo = async name => {
        const response=await fetch(origin+'/demo'+name,{redirect:'error'})
        if(!response.ok)throw Error('Missing demo asset '+name)
        return Buffer.from(await response.arrayBuffer())
    }
    const portal=variant==='portal'
    let preview, sample
    if(portal){
        // Keep the actual WASM binary and generated bindings intact. Only the
        // benchmark host reports capacity, never memory contents or user data.
        const page=(await demo('')).toString()
        const paths=[...page.matchAll(/"(\/demo\/portal\/[^"]+)"/g)].map(m=>m[1])
        const script=paths.find(path=>path.endsWith('/portal.js'))
        for(const file of ['quill_studio.js','drawable.js'])paths.push(script.replace(/portal.js$/,file))
        for(const path of paths){
            let data=await demo(path.slice(5))
            if(path===script){
                const init='.then(()=>launch_portal())'
                if(!data.includes(init))throw Error('Portal startup changed')
                data=data.toString().replace(init,`.then(exports=>{
                    document.addEventListener('capacity',()=>document.body.dataset.capacity=exports.memory.buffer.byteLength)
                    launch_portal()
                })`)
            }
            const key=register(path.split('/').pop(),data)
            files.set(path,files.get(key))
        }
        preview=register('portal.html',page,'no-store')
    }else{
        // Fingerprint leaves first, then their importers. A CSS change should never
        // invalidate a multi-megabyte binary. Keep the mutable snapshot outside the graph.
        const wasm=register('quill_studio_bg.wasm',await local('quill_studio_bg.wasm'))
        const glue=register('quill_studio.js',(await local('quill_studio.js')).toString()
            .replaceAll('quill_studio_bg.wasm',wasm))
        const script=register('studio.js',(await local('studio.js')).toString()
            .replaceAll('./quill_studio.js',glue))
        const icon=register('power-word-quill.svg',await local('power-word-quill.svg'))
        const style=register('studio.css',await local('studio.css'))
        preview=register('index.html',(await local('index.html')).toString()
            .replaceAll('quill_studio_bg.wasm',wasm).replaceAll('studio.js',script)
            .replaceAll('studio.css',style).replaceAll('power-word-quill.svg',icon),'no-cache')
        const snapshot=await local('lantern-coast.json')
        sample=function(extra=false) {
            const data=JSON.parse(snapshot)
            if(extra)data.items.push({id:'new',title:'A returning visitor',kind:'note'})
            register('lantern-coast.json',JSON.stringify(data),'private, no-store')
        }
        sample()

    }

    // Serve the actual server bundle. Its tour data is embedded inside app.js.
    const beacon=register('beacon.png',await demo('/beacon.png'))
    const chart=register('chart.png',await demo('/chart.png'))
    const logo=register('logo.svg',await demo('/power-word-quill.svg'))
    if(portal)files.set('/demo/power-word-quill.svg',files.get(logo))
    files.set('/demo/chart.png',files.get(chart))
    files.set('/demo/beacon.png',files.get(beacon))
    const rewrite = data => data.toString().replaceAll('/demo/beacon.png',beacon)
        .replaceAll('/demo/chart.png',chart).replaceAll('/demo/power-word-quill.svg',logo)
    const css=register('style.css',rewrite(await demo('/style.css')).replaceAll('url(./beacon.png)','url('+beacon+')'))
    const js=register('app.js',rewrite(await demo('/app.js')))
    const baseline=register('demo.html',rewrite(await demo(portal?'?classic=1':''))
        .replaceAll('/demo/style.css',css).replaceAll('/demo/app.js',js),portal?'no-store':'no-cache')

    const server=createServer((req,res)=>{
        const path=req.url.split('?')[0]
        const file=files.get(path)
        if(req.method!=='GET'||!file)return res.writeHead(404).end()
        const {body,compressed,type,policy}=file
        const br=compressed!==body && /(?:^|,)\s*br\s*(?:,|$)/i.test(req.headers['accept-encoding']||'')
        const sent=br?compressed:body
        const immutable=policy==='immutable'
        requests.push({path,immutable,br,bytes:sent.length})
        res.writeHead(200,{
            'Content-Type':mime[type],
            'Content-Length':sent.length,
            'Cache-Control':immutable?'public, max-age=31536000, immutable':policy,
            'X-Content-Type-Options':'nosniff',
            'Vary':'Accept-Encoding',
            ...(br?{'Content-Encoding':'br'}:{})
        }).end(sent)
    })
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    const base='http://127.0.0.1:'+server.address().port
    return {baseline:base+baseline, preview:base+preview, sample, requests, close(){server.close()}}
}
