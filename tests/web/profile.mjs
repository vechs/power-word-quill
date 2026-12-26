// A fresh browser profile per run. Only the release editor and a synthetic
// transcript are served, on a random loopback path. No debugging port needed.
import {readFile} from 'node:fs/promises'
import {arch,platform} from 'node:os'
import {browser,bundle,files} from './harness.mjs'

const count = Number(process.argv[2] ?? 3600)
const runs = Number(process.argv[3] ?? 3)
if (!Number.isInteger(count) || count < 32 || count > 100000 ||
    !Number.isInteger(runs) || runs < 1 || runs > 20) throw Error('Expected 32–100000 rows and 1–20 runs')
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
    const result=await browser(files,{rejectEarly:['confidence.jsonl','flags.json','search.json','editor.js','server.js','speech.js']})
    if(!(result.preview<=result.handoff && result.handoff<=result.ready))throw Error('Missing or disordered startup marks')
    return result
}
console.log(JSON.stringify({platform:platform(),arch:arch(),count,wasmBytes:files.get('quill_web_bg.wasm')[1].length,
    feedBytes:Buffer.byteLength(feed),timingUnit:'ms'}))
for(let i=0;i<runs;i++) console.log(JSON.stringify(await run(),(_,v)=>typeof v==='number'?Math.round(v*100)/100:v))
