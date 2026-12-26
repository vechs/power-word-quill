// A fresh browser profile per run. Only the release editor and a synthetic
// transcript are served, on a random loopback path. No debugging port needed.
import {spawn} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {once} from 'node:events'
import {mkdtemp, readFile, rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {arch, platform, tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

const count = Number(process.argv[2] ?? 3600)
const runs = Number(process.argv[3] ?? 3)
if (!Number.isInteger(count) || count < 32 || count > 100000 ||
    !Number.isInteger(runs) || runs < 1 || runs > 20) throw Error('Expected 32–100000 rows and 1–20 runs')
const chrome = process.env.PWQ_CHROME || ({
    darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
})[platform()] || 'google-chrome'
const bundle = new URL('../../dist/web/',import.meta.url)
const files = new Map()
const types = {js:'text/javascript',css:'text/css',json:'application/json',wasm:'application/wasm',svg:'image/svg+xml'}
for (const file of ['reader.css','reader.js','snapshot.js','find.js','power-word-quill.svg','quill_web.js',
    'quill_web_bg.wasm', ...['en','fr','de','es','ja','ko','zh-CN'].map(lang=>'locales/'+lang+'.json')]) {
    files.set(file,[types[file.split('.').at(-1)],await readFile(new URL(file,bundle))])
}
const page = (await readFile(new URL('index.html',bundle),'utf8'))
    .replace('<html ','<html data-hosted ')
    .replace('</head>','<script src="./profile.js"></script></head>')
files.set('', ['text/html',page])
files.set('session.json',['application/json',JSON.stringify({count,audio:[],references:false,title:'Test voyage'})])
const feed = Array.from({length:count},(_,i)=>JSON.stringify({
    seq:i+1,start_ms:4000*i,type:'speech',tag:i%3?'rules':'ic',speaker:i%2?'Robin':'Alex',
    text:i%2?'The harbour bell rang at sunrise.':'Our guide unfolded the map.'
})+'\n').join('')
files.set('session.jsonl',['application/x-ndjson',feed])

// This script exists only in the test server. Exercise the reader's actual
// keyboard path and validate counts, including a combined tag and text search.
async function probe(count) {
    const mark = name=>performance.getEntriesByName('pwq-'+name,'mark')[0]?.startTime
    let paint = null
    if (PerformanceObserver.supportedEntryTypes.includes('element')) {
        new PerformanceObserver(list=>{
            for(const entry of list.getEntries()) if(entry.identifier==='pwq-first-line') paint=entry.startTime
        }).observe({type:'element',buffered:true})
    }
    const frame = ()=>new Promise(resolve=>requestAnimationFrame(resolve))
    const report = values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    while (!mark('ready')) {
        if (performance.now()>30000) {
            return report({error:mark('renderer')?'Reader not ready':'Renderer unavailable'})
        }
        await frame()
    }
    const input = document.getElementById('find')
    const output = document.getElementById('count')
    if (input.disabled || output.value!==count+' / '+count) return report({error:'Incomplete session'})
    await frame()
    const samples=[]
    for (let i=0;i<10;i++) {
        input.value = i%2?'tag:ic "harbour"':'harbour'
        const start=performance.now()
        input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}))
        const expected = i%2 ? Math.floor((count+2)/6) : Math.floor(count/2)
        if (output.value!==expected+' / '+count) return report({error:'Unexpected search result count'})
        samples.push(performance.now()-start)
        await frame()
    }
    samples.sort((a,b)=>a-b)
    return report({
        chrome:navigator.userAgent.match(/Chrome\/[0-9.]+/)?.[0],
        preview:mark('first-rows'), firstPaint:paint, renderer:mark('renderer'),
        handoff:mark('searchable'), ready:mark('ready'),
        searchMedian:(samples[4]+samples[5])/2, searchMax:samples[9]
    })
}
files.set('profile.js',['text/javascript','('+probe.toString()+')('+count+')'])

async function run(){
    const profile = await mkdtemp(join(tmpdir(),'pwq-profile-'))
    const path = '/'+randomUUID()+'/'
    let browser, timeout, origin
    const early = new Set()
    const server = createServer()
    try {
        const results = new Promise((resolve,reject)=>{
            timeout=setTimeout(()=>reject(Error('Browser timed out')),45000)
            server.on('request',(req,res)=>{
                if(!req.url.startsWith(path))return res.writeHead(404).end()
                const name=req.url.slice(path.length)
                if(name==='results' && req.method==='POST' && req.headers.origin===origin){
                    let data=''
                    req.on('data',chunk=>{if(data.length<1024)data+=chunk})
                    req.on('end',()=>{
                        res.writeHead(204).end()
                        try { resolve(JSON.parse(data)) } catch { reject(Error('Invalid profile report')) }
                    })
                    return
                }
                if (['confidence.jsonl','flags.json','search.json','editor.js'].includes(name)) early.add(name)
                if(!files.has(name) || req.method!=='GET')return res.writeHead(404).end()
                const [type,body]=files.get(name)
                res.setHeader('Content-Type',type+'; charset=utf-8')
                if (name.endsWith('.wasm')) res.setHeader('Content-Type',type)
                res.setHeader('Cache-Control','no-store')
                res.end(body)
            })
        })
        server.listen(0,'127.0.0.1')
        await once(server,'listening')
        origin='http://127.0.0.1:'+server.address().port
        browser=spawn(chrome,['--headless','--disable-background-networking','--disable-extensions',
            '--disable-sync','--no-first-run','--no-default-browser-check','--user-data-dir='+profile,origin+path],{stdio:'ignore'})
        const exited=once(browser,'exit')
        const result=await Promise.race([results,exited.then(()=>{throw Error('Browser exited before reporting')})])
        if(result.error)throw Error(result.error)
        if(early.size)throw Error('Unexpected eager loads: '+Array.from(early).join(', '))
        if(!(result.preview<=result.handoff && result.handoff<=result.ready))throw Error('Missing or disordered startup marks')
        return result
    } finally {
        clearTimeout(timeout)
        server.close()
        server.closeAllConnections()
        if(browser?.pid && browser.exitCode==null && browser.signalCode==null){
            const exit=once(browser,'exit')
            browser.kill()
            await Promise.race([exit,delay(3000,null,{ref:false})])
        }
        await rm(profile,{recursive:true,force:true,maxRetries:3})
    }
}
console.log(JSON.stringify({platform:platform(),arch:arch(),count,wasmBytes:files.get('quill_web_bg.wasm')[1].length,
    feedBytes:Buffer.byteLength(feed),timingUnit:'ms'}))
for(let i=0;i<runs;i++) console.log(JSON.stringify(await run(),(_,v)=>typeof v==='number'?Math.round(v*100)/100:v))
