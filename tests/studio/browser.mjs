// Isolated Chrome instance. No debugging TCP port, browser profile or external packages.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp, rm, writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

const chrome = process.env.PWQ_CHROME || ({
    darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
    win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'
})[process.platform] || 'google-chrome'

export async function withBrowser(url, run, deviceScaleFactor = 1, timeoutMs = 35000) {
    const profile = await mkdtemp(join(tmpdir(),'pwq-studio-'))
    const child = spawn(chrome,['--headless','--force-device-scale-factor='+deviceScaleFactor,'--remote-debugging-pipe','--no-first-run',
        '--disable-background-networking','--disable-extensions','--disable-sync',
        '--no-default-browser-check','--lang=en-US','--user-data-dir='+profile,'about:blank'],
        {stdio:['ignore','ignore','ignore','pipe','pipe']})
    const exited = once(child,'exit')
    let id = 0, buffer = '', sessionId
    const pending = new Map()
    const call = (method,params={}) => new Promise((resolve,reject)=>{
        pending.set(++id,{resolve,reject})
        child.stdio[3].write(JSON.stringify({method,params,id,sessionId})+'\0')
    })
    child.stdio[4].setEncoding('utf8').on('data',chunk=>{
        buffer += chunk
        for(let end; (end=buffer.indexOf('\0'))>=0;){
            const msg=JSON.parse(buffer.slice(0,end))
            buffer=buffer.slice(end+1)
            if (msg.method==='Runtime.exceptionThrown')
                console.error(msg.params.exceptionDetails.exception?.description)
            if(msg.method==='Runtime.consoleAPICalled' && msg.params.type==='error')
                console.error(msg.params.args.map(a=>a.value||a.description))
            if(!msg.id)continue
            const request=pending.get(msg.id)
            pending.delete(msg.id)
            if(msg.error)request.reject(Error(msg.error.message))
            else request.resolve(msg.result)
        }
    })
    const evaluate = async expression=>{
        const response = await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true})
        if(response.exceptionDetails)throw Error(response.exceptionDetails.exception?.description)
        return response.result.value
    }
    const click = async (x,y)=>{
        for(const type of ['mouseMoved','mousePressed','mouseReleased'])
            await call('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1})
    }
    const capture = async file=>{
        const {data}=await call('Page.captureScreenshot')
        await writeFile(file,Buffer.from(data,'base64'))
    }
    const wait = async expression=>{
        for(let i=0;i<400;i++){
            if(await evaluate(expression))return
            await delay(25)
        }
        throw Error('Timed out waiting for '+expression+' '+await evaluate('document.body?.innerText.slice(0,100)'))
    }
    async function measure(){
        const {targetId}=await call('Target.createTarget',{url:'about:blank'})
        sessionId=(await call('Target.attachToTarget',{targetId,flatten:true})).sessionId
        await call('Runtime.enable')
        await call('Emulation.setDeviceMetricsOverride',{width:1360,height:850,deviceScaleFactor,mobile:false})
        async function visit(destination) {
            await call('Page.navigate',{url:destination})
            // Match the document navigation, even if the SPA already canonicalised
            // its route with replaceState before the driver regained control.
            await wait('performance.getEntriesByType("navigation")[0]?.name.split("#")[0] === '+JSON.stringify(new URL(destination).href.split('#')[0])+' && !!document.body')
        }
        await visit(url)
        return run({evaluate,click,wait,capture,call,visit,pid:child.pid})
    }
    try {
        return await Promise.race([measure(),exited.then(()=>{throw Error('Chrome stopped')}),
            delay(timeoutMs,null,{ref:false}).then(()=>{throw Error('Browser timeout')})])
    } finally {
        if(child.pid && child.exitCode===null){
            child.kill()
            await Promise.race([exited,delay(3000,null,{ref:false})])
        }
        await rm(profile,{recursive:true,force:true,maxRetries:3})
    }
}
