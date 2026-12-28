// Exercise the real server UI in an isolated Chrome profile. No PWQ instance,
// password or existing browser session is used.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp,readFile,rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

// Exercise actual in-page controls rather than stubbing browser prompts.
function answerDialogs(decide) {
    const observer=new MutationObserver(()=>{
        const dialog=document.querySelector('.pwq-confirm[open]')
        if (!dialog) return
        const yes=decide(dialog.querySelector('p').textContent)
        dialog.querySelector(yes?'button.primary':'button:not(.primary)').click()
    })
    observer.observe(document.body,{childList:true})
}

export async function checkBrowser(suite,probe,{extra=[],options=[],locale='en',editor=false,demoOrigin}={}){
    const web=new URL('../../crates/quill_server/web/',import.meta.url)
    const assets=new Map()
    for(const name of ['index.html','app.js','invitation-tabs.js','style.css','power-word-quill.svg',...extra]){
        const body=await readFile(new URL(name,web),'utf8')
        assets.set('/'+name,body)
    }
    const shared=async name=>readFile(new URL(name,web),'utf8')
    const icons=await Promise.all(['emoji-add.svg','home.svg','globe.svg','eye.svg','eye-closed.svg'].map(shared))
    assets.set('/app.js','const pwqIcons='+JSON.stringify(icons)+';\n'+await shared('account.js')+await shared('confirm.js')+await shared('player.js')+await shared('emoji.js')+await shared('players.js')+await shared('collections.js')+await shared('transfers.js')+await shared('turns.js')+await shared('knowledge.js')+await shared('annotations.js')+await shared('search.js')+await shared('intelligence.js')+await shared('foundry.js')+await shared('home.js')+await shared('invitations.js')+assets.get('/app.js'))
    assets.set('/style.css',assets.get('/style.css')+await shared('controls.css'))
    const messages=await readFile(new URL('messages.json',web),'utf8')
    const prefix=answerDialogs.toString()+'\n'+"Object.defineProperty(navigator,'languages',{value:["+JSON.stringify(locale)+"]});\nconst pwqMessages = "+messages+";\n"
    if(demoOrigin){
        // Exercise the compiled bundle with the real page policy. The test
        // reports via a same-origin image since connect-src is disabled.
        assets.clear()
        for(const path of ['/demo','/demo/app.js','/demo/style.css','/demo/power-word-quill.svg','/demo/chart.png','/demo/beacon.png']){
            const response=await fetch(demoOrigin+path)
            if(!response.ok)throw Error(path+' missing')
            assets.set(path,Buffer.from(await response.arrayBuffer()))
        }
        const setup=`Date.now=()=>Number(sessionStorage.getItem('test.now')||60000);
            if(!sessionStorage.getItem('test.stage'))sessionStorage.setItem('pwq.token','untouched');
            Object.defineProperty(navigator,'languages',{value:['en']});
            window.addEventListener('securitypolicyviolation',()=>sessionStorage.setItem('test.violation','true'));
        `
        assets.set('/demo/app.js',setup+assets.get('/demo/app.js')+'\n;('+probe.toString()+`)().then(()=> 'ok',e=>String(e)).then(r=>{
            if(r!=='pending')new Image().src='/result?'+encodeURIComponent(r)
        })`)
    }else{
        assets.set('/app.js',prefix+assets.get('/app.js')+'\n;('+probe.toString()+`)().then(()=>'ok',error=>'failed: '+String(error)).then(body=>fetch('/result',{method:'POST',body}))`)
    }
    const chrome=process.env.PWQ_CHROME||({darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'})[process.platform]||'google-chrome'
    const dir=await mkdtemp(join(tmpdir(),'pwq-'+suite.toLowerCase()+'-'))
    const server=createServer()
    let browser,timer,origin
    try{
        const result=new Promise((resolve,reject)=>{
            timer=setTimeout(()=>reject(Error(suite+' test timed out')),20000)
            server.on('request',(req,res)=>{
                if(demoOrigin&&req.url.startsWith('/result?')){
                    res.writeHead(204).end()
                    const message=decodeURIComponent(req.url.slice(8))
                    if(message==='ok')resolve()
                    else reject(Error(message))
                }else if(req.url==='/result' && req.method==='POST' && req.headers.origin===origin){
                    let text=''
                    req.on('data',chunk=>{if(text.length<500)text+=chunk})
                    req.on('end',()=>{res.writeHead(204).end();if(text==='ok')resolve();else reject(Error(text||'Empty test result'))})
                }else if(editor && req.url==='/editor/index.html' && req.method==='HEAD'){
                    res.writeHead(200).end()
                }else if(assets.has(req.url)){
                    const mime=req.url==='/demo'?'text/html':{svg:'image/svg+xml',png:'image/png',js:'text/javascript',css:'text/css',html:'text/html'}[req.url.split('.').pop()]
                    res.setHeader('Content-Type',mime+';charset=utf-8')
                    res.end(assets.get(req.url))
                }else res.writeHead(404).end()
            })
        })
        server.listen(0,'127.0.0.1')
        await once(server,'listening')
        origin='http://127.0.0.1:'+server.address().port
        browser=spawn(chrome,['--headless',...options,'--disable-background-networking','--disable-extensions','--disable-sync',
            '--no-first-run','--no-default-browser-check','--user-data-dir='+dir,origin+(demoOrigin?'/demo':'/index.html')],{stdio:'ignore'})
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
