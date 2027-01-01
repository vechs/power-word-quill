// A fresh WebDriver profile per benchmark. Reuse the same ordinary tab and
// HTTP cache for repeat visits, never a contributor's personal profile.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp,rm,writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

const binary=process.env.PWQ_FIREFOX || (process.platform==='darwin'
    ? '/Applications/Firefox.app/Contents/MacOS/firefox' : undefined)

export async function withFirefox(url,run,{emulateViewport=false}={}) {
    const origin=new URL(url)
    if(origin.protocol!=='http:' || origin.hostname!=='127.0.0.1')throw Error('Expected local Studio server')
    const profiles=await mkdtemp(join(tmpdir(),'pwq-studio-firefox-'))
    const child=spawn('geckodriver',['--host','127.0.0.1','--port','0','--profile-root',profiles],
        {stdio:['ignore','pipe',process.env.PWQ_FIREFOX_DEBUG ? 'inherit' : 'ignore']})
    const exited=once(child,'exit')
    let endpoint,session='',starting=true
    async function request(method,path,data) {
        // A cold Firefox profile and the first software-rendered page on
        // Linux CI can take longer than an ordinary interaction. Never replay
        // a timed-out command, especially an input or a form submission.
        const timeout=starting && method!=='DELETE' ? 90000 : 30000
        const signal=AbortSignal.timeout(timeout)
        let response,value
        try{
            response=await fetch(endpoint+session+path,{method,redirect:'error',
                headers:{'Content-Type':'application/json'},body:JSON.stringify(data),signal})
            value=(await response.json()).value
        }catch(error){
            if(!signal.aborted)throw error
            const operation=path.startsWith('/element/')?'/element':path||'/session'
            throw Error('Firefox WebDriver '+method+' '+operation+' timed out after '+timeout+' ms',{cause:error})
        }
        if(!response.ok)throw Error(value?.message || 'WebDriver error '+response.status)
        return value
    }
    const post=(path,data)=>request('POST',path,data)
    const evaluate=expression=>post('/execute/sync',{script:'return ('+expression+'\n)',args:[]})
    const accessible=async selector=>{
        const el=await post('/element',{using:'css selector',value:selector})
        const path='/element/'+el['element-6066-11e4-a52e-4f735466cecf']
        return {role:await request('GET',path+'/computedrole'),name:await request('GET',path+'/computedlabel')}
    }
    const click=(x,y)=>post('/actions',{actions:[{
        type:'pointer',id:'mouse',parameters:{pointerType:'mouse'},actions:[
            {type:'pointerMove',duration:0,origin:'viewport',x,y},
            {type:'pointerDown',button:0},{type:'pointerUp',button:0}
        ]
    }]})
    const key=value=>post('/actions',{actions:[{
        type:'key',id:'keyboard',actions:[{type:'keyDown',value},{type:'keyUp',value}]
    }]})
    const wait=async expression=>{
        // Only return a boolean to WebDriver. A matching node can be replaced
        // during the next render before Firefox serialises the element handle.
        const predicate='Promise.resolve(('+expression+'\n)).then(Boolean)'
        for(let i=0;i<400;i++){
            if(await evaluate(predicate))return
            await delay(25)
        }
        throw Error('Timed out waiting for '+expression+' '+await evaluate('document.body?.innerText.slice(0,100)'))
    }
    const visit=async target=>{
        if(new URL(target).origin!==origin.origin)throw Error('Expected same Studio origin')
        await post('/url',{url:target})
        // Match the document navigation, even if the SPA already canonicalised
        // its route with replaceState before the driver regained control.
        await wait('performance.getEntriesByType("navigation")[0]?.name.split("#")[0] === '+JSON.stringify(new URL(target).href.split('#')[0])+' && !!document.body')
    }
    try {
        const ready=new Promise(resolve=>{
            let log=''
            child.stdout.setEncoding('utf8').on('data',chunk=>{
                if(endpoint)return
                log=(log+chunk).slice(-2048)
                const match=log.match(/Listening on 127\.0\.0\.1:(\d+)\s/)
                if(match)resolve('http://127.0.0.1:'+match[1])
            })
        })
        endpoint=await Promise.race([ready,exited.then(()=>{throw Error('geckodriver stopped')}),
            delay(10000,null,{ref:false}).then(()=>{throw Error('geckodriver startup timeout')})])
        const {sessionId,capabilities}=await post('/session',{capabilities:{alwaysMatch:{
            browserName:'firefox',...(emulateViewport?{webSocketUrl:true}:{}),'moz:firefoxOptions':{binary,args:process.env.PWQ_FIREFOX_DISPLAY?[]:['-headless']}
        }}})
        session='/session/'+sessionId
        // WebDriver sizes the outer frame. Compensate for Firefox's toolbar.
        const {width,height}=await evaluate('({width:1360+outerWidth-innerWidth,height:850+outerHeight-innerHeight})')
        await post('/window/rect',{width,height})
        // Desktop Firefox clamps its outer frame to 500 px. An opt-in
        // WebDriver BiDi viewport can exercise the actual phone breakpoints.
        const resize=async(width,height,devicePixelRatio=1)=>{
            const endpoint=new URL(capabilities.webSocketUrl)
            if(endpoint.protocol!=='ws:'||!['localhost','127.0.0.1','[::1]'].includes(endpoint.hostname))
                throw Error('Expected the local WebDriver BiDi endpoint')
            const socket=new WebSocket(endpoint)
            const signal=AbortSignal.timeout(5000)
            try{
                await once(socket,'open',{signal})
                const context=await request('GET','/window')
                const params={context,viewport:{width,height},devicePixelRatio}
                socket.send(JSON.stringify({id:1,method:'browsingContext.setViewport',params}))
                const [event]=await once(socket,'message',{signal})
                if(JSON.parse(event.data).type!=='success')throw Error('Firefox could not emulate the viewport')
            }finally{socket.close()}
        }
        await visit(url)
        starting=false
        const capture=async file=>writeFile(file,Buffer.from(await request('GET','/screenshot'),'base64'))
        return await run({evaluate,accessible,click,key,wait,visit,capture,...(emulateViewport?{resize}:{}),pid:capabilities['moz:processID']})
    }finally{
        if(session)await request('DELETE','').catch(()=>{})
        if(child.pid && child.exitCode===null){
            child.kill()
            await Promise.race([exited,delay(3000,null,{ref:false})])
        }
        await rm(profiles,{recursive:true,force:true,maxRetries:3})
    }
}
