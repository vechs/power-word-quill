// Exercise the real server UI in an isolated Chrome profile. No PWQ instance,
// password or existing browser session is used.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp,readFile,rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

async function probe(){
    const check=(condition,reason)=>{if(!condition)throw Error(reason)}
    const wait=async(condition,reason)=>{
        for(let i=0;i<180;i++){
            if(condition())return
            await new Promise(resolve=>setTimeout(resolve,25))
        }
        throw Error(reason)
    }
    const dialog=()=>document.querySelector('dialog[open]')
    const control=text=>Array.from(dialog().querySelectorAll('button')).find(b=>b.textContent===text)
    async function click(text){
        await wait(()=>control(text)&&!control(text).disabled,'missing '+text)
        await control(text).onclick()
    }
    let calls=0,uploads=0,stream
    // Override before launching the control. No browser permission request,
    // hardware input, device enumeration or captured media is involved.
    const source=new AudioContext({sampleRate:16000})
    const oscillator=source.createOscillator(),sink=source.createMediaStreamDestination()
    oscillator.connect(sink)
    oscillator.start()
    Object.defineProperty(navigator.mediaDevices,'getUserMedia',{value:async()=>{
        calls++
        await source.resume()
        stream=sink.stream
        return stream
    }})
    const uuid=()=>crypto.randomUUID()
    const space=uuid(),campaign=uuid(),session=uuid(),room=uuid(),id=uuid()
    const path='/workspaces/'+space+'/sessions/'+campaign+'/'+session
    const invite=location.origin+'/#mic='+[space,campaign,session,room].join('/')
    const server={host:true,room,opened:Date.now()-3000,participants:[]}
    const key=btoa('x'.repeat(32)),track='pwq-mic-River-'+uuid().replaceAll('-','')
    const mock=async(url,method,body)=>{
        if(url.endsWith('/microphone'))return {...server,now:Date.now()}
        if(url.endsWith('/'+room)){
            if(body.action==='consent'){
                server.participants=[{track,id,mine:true,state:'recording'}]
                return {track,id,key}
            }
            if(body.action==='stop'){server.participants[0].state='stopped';return {key}}
            return {}
        }
        if(url.endsWith('/uploads/'+id))return {offset:0}
        if(method==='PUT'&&url.endsWith('/audio/'+track)){
            uploads++
            if(uploads===1)throw Error('Simulated outage')
            const bytes=new Uint8Array(await body.arrayBuffer())
            check(new TextDecoder().decode(bytes.slice(0,4))==='RIFF','invalid WAV header')
            check(bytes.slice(44,60000).every(n=>!n),'wrong room padding')
            check(bytes.slice(60000).some(n=>n),'missing synthetic audio')
            server.participants[0].state='uploaded'
            return {offset:bytes.length}
        }
        throw Error('unexpected request')
    }
    const mic=await import('/microphone.js')
    const open=()=>mic.show({path,title:'Synthetic room',request:mock,button,el,expected:room,valid:()=>true,refresh:async()=>{}})
    await open()
    check(dialog().querySelector('[readonly]').value===invite,'invitation contains more than room coordinates')
    await click('Start microphone')
    check(!calls,'mic opened without explicit consent')
    dialog().querySelector('input[placeholder]').value='River'
    dialog().querySelector('[type=checkbox]').checked=true
    await click('Start microphone')
    await wait(()=>dialog().textContent.includes('room offset'),'no encrypted audio saved')
    await click('Stop microphone')
    check(calls===1&&stream.getTracks().every(t=>t.readyState==='ended'),'input still active')
    check(!uploads,'automatic upload')
    window.confirm=()=>true
    await click('Upload saved audio')
    check(uploads===1&&dialog().textContent.includes('Simulated outage'),'failure was hidden')
    await click('Close')
    await wait(()=>!dialog(),'close failed')
    await open()
    await click('Upload saved audio')
    check(calls===1&&uploads===2&&dialog().textContent.includes('Shared with the session'),'retry failed')
    await click('Close')
    await source.close()
}

const web=new URL('../../crates/quill_server/web/',import.meta.url)
const assets=new Map()
for(const name of ['index.html','app.js','style.css','microphone.js','pcm.js']){
    const body=await readFile(new URL(name,web),'utf8')
    assets.set('/'+name,body)
}
assets.set('/app.js',assets.get('/app.js')+'\n;('+probe.toString()+`)().then(()=>'',error=>error.message).then(body=>fetch('/result',{method:'POST',body}))`)
const chrome=process.env.PWQ_CHROME||({darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'})[process.platform]||'google-chrome'
const dir=await mkdtemp(join(tmpdir(),'pwq-mic-'))
const server=createServer()
let browser,timer,origin
try{
    const result=new Promise((resolve,reject)=>{
        timer=setTimeout(()=>reject(Error('Microphone test timed out')),20000)
        server.on('request',(req,res)=>{
            if(req.url==='/result' && req.method==='POST' && req.headers.origin===origin){
                let text=''
                req.on('data',chunk=>{if(text.length<500)text+=chunk})
                req.on('end',()=>{res.writeHead(204).end();if(text)reject(Error(text));else resolve()})
            }else if(assets.has(req.url)){
                const mime={js:'text/javascript',css:'text/css',html:'text/html'}[req.url.split('.').pop()]
                res.setHeader('Content-Type',mime+';charset=utf-8')
                res.end(assets.get(req.url))
            }else res.writeHead(404).end()
        })
    })
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    origin='http://127.0.0.1:'+server.address().port
    browser=spawn(chrome,['--headless','--autoplay-policy=no-user-gesture-required','--disable-background-networking','--disable-extensions','--disable-sync',
        '--no-first-run','--no-default-browser-check','--user-data-dir='+dir,origin+'/index.html'],{stdio:'ignore'})
    await Promise.race([result,once(browser,'exit').then(()=>{throw Error('Browser exited')})])
    console.log('Microphone browser checks passed')
}finally{
    clearTimeout(timer)
    server.close()
    server.closeAllConnections()
    if(browser?.pid && browser.exitCode==null && browser.signalCode==null){
        const exit=once(browser,'exit')
        browser.kill()
        await Promise.race([exit,delay(3000,null,{ref:false})])
    }
    await rm(dir,{recursive:true,force:true,maxRetries:3})
}
