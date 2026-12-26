// Exercise the real server UI in an isolated Chrome profile. No PWQ instance,
// password or existing browser session is used.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp,readFile,rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

export async function checkBrowser(suite,probe,{extra=[],options=[],locale='en',editor=false}={}){
    const web=new URL('../../crates/quill_server/web/',import.meta.url)
    const assets=new Map()
    for(const name of ['index.html','app.js','style.css',...extra]){
        const body=await readFile(new URL(name,web),'utf8')
        assets.set('/'+name,body)
    }
    const messages=await readFile(new URL('messages.json',web),'utf8')
    const prefix="Object.defineProperty(navigator,'languages',{value:["+JSON.stringify(locale)+"]});\nconst pwqMessages = "+messages+";\n"
    assets.set('/app.js',prefix+assets.get('/app.js')+'\n;('+probe.toString()+`)().then(()=>'ok',error=>'failed: '+String(error)).then(body=>fetch('/result',{method:'POST',body}))`)
    const chrome=process.env.PWQ_CHROME||({darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'})[process.platform]||'google-chrome'
    const dir=await mkdtemp(join(tmpdir(),'pwq-'+suite.toLowerCase()+'-'))
    const server=createServer()
    let browser,timer,origin
    try{
        const result=new Promise((resolve,reject)=>{
            timer=setTimeout(()=>reject(Error(suite+' test timed out')),20000)
            server.on('request',(req,res)=>{
                if(req.url==='/result' && req.method==='POST' && req.headers.origin===origin){
                    let text=''
                    req.on('data',chunk=>{if(text.length<500)text+=chunk})
                    req.on('end',()=>{res.writeHead(204).end();if(text==='ok')resolve();else reject(Error(text||'Empty test result'))})
                }else if(editor && req.url==='/editor/index.html' && req.method==='HEAD'){
                    res.writeHead(200).end()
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
        browser=spawn(chrome,['--headless',...options,'--disable-background-networking','--disable-extensions','--disable-sync',
            '--no-first-run','--no-default-browser-check','--user-data-dir='+dir,origin+'/index.html'],{stdio:'ignore'})
        await Promise.race([result,once(browser,'exit').then(()=>{throw Error('Browser exited')})])
        console.log(suite+' browser checks passed')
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
}
