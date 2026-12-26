// Serve only the release assets and supplied synthetic fixtures on loopback.
import {spawn} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {once} from 'node:events'
import {mkdtemp, readFile, rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {platform, tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

const chrome = process.env.PWQ_CHROME || ({
    darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
})[platform()] || 'google-chrome'
export const bundle = new URL('../../dist/web/',import.meta.url)
export const files = new Map()
const types = {js:'text/javascript',css:'text/css',json:'application/json',wasm:'application/wasm',svg:'image/svg+xml'}
for (const file of ['reader.css','reader.js','server.js','editor.js','speech.js','text.js','snapshot.js','find.js','power-word-quill.svg','quill_web.js',
    'quill_web_bg.wasm', ...['en','fr','de','es','ja','ko','zh-CN'].map(lang=>'locales/'+lang+'.json')]) {
    files.set(file,[types[file.split('.').at(-1)],await readFile(new URL(file,bundle))])
}

export async function browser(files,{path='/'+randomUUID()+'/',query='',rejectEarly=[],compact=false}={}){

    const profile = await mkdtemp(join(tmpdir(),'pwq-profile-'))
    let browser, timeout, origin, audioRequested=false
    const early = new Set()
    const server = createServer()
    try {
        const results = new Promise((resolve,reject)=>{
            timeout=setTimeout(()=>reject(Error('Browser timed out')),45000)
            server.on('request',(req,res)=>{
                if(!req.url.startsWith(path))return res.writeHead(404).end()
                const name=req.url===path+query ? "" : req.url.slice(path.length)
                if(name==='results' && req.method==='POST' && req.headers.origin===origin){
                    let data=''
                    req.on('data',chunk=>{if(data.length<1024)data+=chunk})
                    req.on('end',()=>{
                        res.writeHead(204).end()
                        try { resolve(JSON.parse(data)) } catch { reject(Error('Invalid profile report')) }
                    })
                    return
                }
                if (name==='request-audio' && req.method==='POST' && req.headers.origin===origin) {
                    audioRequested=true
                    return res.writeHead(204).end()
                }
                if (rejectEarly.includes(name) || (name.startsWith('audio/') && !audioRequested)) early.add(name)
                if(!files.has(name) || req.method!=='GET')return res.writeHead(404).end()
                const [type,body]=files.get(name)
                res.setHeader('Content-Type',type+'; charset=utf-8')
                res.setHeader('Cache-Control','no-store')
                if (name.endsWith('.wasm') || type.startsWith('audio/')) res.setHeader('Content-Type',type)
                if (type==='audio/wav') {
                    res.setHeader('Accept-Ranges','bytes')
                    if (req.headers.range) {
                        const range = req.headers.range.match(/^bytes=(\d+)-(\d*)$/)
                        const start = Number(range?.[1])
                        const last = Math.min(Number(range?.[2] || body.length-1),body.length-1)
                        if (!(start<=last)) return res.writeHead(416).end()
                        res.setHeader('Content-Range','bytes '+start+'-'+last+'/'+body.length)
                        res.setHeader('Content-Length',last-start+1)
                        return res.writeHead(206).end(body.subarray(start,last+1))
                    }
                }
                res.end(body)
            })
        })
        server.listen(0,'127.0.0.1')
        await once(server,'listening')
        origin='http://127.0.0.1:'+server.address().port
        const windowSize = compact ? ['--window-size=390,844'] : []
        browser=spawn(chrome,['--headless',...windowSize,'--disable-background-networking','--disable-extensions',
            '--disable-sync','--no-first-run','--no-default-browser-check','--user-data-dir='+profile,origin+path+query],{stdio:'ignore'})
        const exited=once(browser,'exit')
        const result=await Promise.race([results,exited.then(()=>{throw Error('Browser exited before reporting')})])
        if(result.error)throw Error(result.error)
        if(early.size)throw Error('Unexpected eager loads: '+Array.from(early).join(', '))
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
