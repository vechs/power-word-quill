import {checkBrowser} from './browser.mjs'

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
    const open=()=>mic.show({path,title:'Synthetic room',request:mock,button,el,ask,expected:room,valid:()=>true,refresh:async()=>{}})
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
    answerDialogs(()=>true)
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

await checkBrowser('Microphone',probe,{extra:['microphone.js','microphone-io.js','pcm.js'],options:['--autoplay-policy=no-user-gesture-required']})
