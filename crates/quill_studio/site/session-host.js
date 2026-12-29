// Browser primitives only. The portable controller owns selected tracks,
// playback grants, positions, transport commands and submission decisions.
const mount = globalThis.document?.body?.dataset?.base || ''
let player, transfer, jobTimer, resumeJobs, wave

// Observe the playing element only. No second download, microphone request,
// or rerouting of playback through a potentially suspended audio context.
function observeWave(audio) {
    let context
    try {
        const capture = audio.captureStream || audio.mozCaptureStream
        if (!capture || !document.querySelector('.audio-wave')) return
        const stream = capture.call(audio)
        if (!stream.getAudioTracks().length) return
        context = new AudioContext()
        const analyser = context.createAnalyser()
        analyser.fftSize = 256
        context.createMediaStreamSource(stream).connect(analyser)
        const samples = new Uint8Array(analyser.fftSize)
        const svg = document.createElementNS('http://www.w3.org/2000/svg','svg')
        svg.setAttribute('viewBox','0 0 256 64')
        svg.setAttribute('preserveAspectRatio','none')
        svg.setAttribute('aria-hidden','true')
        const path = document.createElementNS(svg.namespaceURI,'path')
        svg.append(path)
        return {
            draw() {
                if (context.state !== 'running') return
                const host = document.querySelector('.audio-wave')
                if (!host) return
                analyser.getByteTimeDomainData(samples)
                path.setAttribute('d', 'M'+Array.from(samples,(v,i)=>i+' '+(v/4)).join(' L'))
                host.replaceChildren(svg)
            },
            close() { context.close().catch(()=>{}) }
        }
    } catch { context?.close().catch(()=>{}) }
}

function stopPlayback() {
    const previous = player
    player = null
    wave?.close()
    wave = null
    previous?.pause()
    previous?.removeAttribute('src')
    previous?.load()
}

export async function sessionEffect(effect, send, token) {
    if (effect.kind.startsWith("s:mic-")) return microphoneIO(effect,send,token)
    switch (effect.kind) {
    case 's:job-timer':
        clearTimeout(jobTimer)
        if (resumeJobs) document.removeEventListener('visibilitychange', resumeJobs)
        resumeJobs = () => {
            if (!document.hidden) {
                clearTimeout(jobTimer)
                send('s:poll', effect.path)
            }
        }
        document.addEventListener('visibilitychange', resumeJobs)
        if (effect.ms) jobTimer = setTimeout(resumeJobs, effect.ms)
        break
    case 's:timestamp': {
        const time = new Date(effect.local)
        const stamp = Number.isSafeInteger(time.getTime()) && time.getFullYear() === Number(effect.local.slice(0,4)) &&
            time.getMonth() + 1 === Number(effect.local.slice(5,7)) && time.getDate() === Number(effect.local.slice(8,10)) &&
            time.getHours() === Number(effect.local.slice(11,13)) && time.getMinutes() === Number(effect.local.slice(14,16)) ?
            time.getTime() : null
        send('s:scheduled',JSON.stringify({stamp,local:effect.local,operation:effect.operation}))
        break
    }
    case 's:stop':
        clearTimeout(jobTimer)
        if (resumeJobs) document.removeEventListener('visibilitychange', resumeJobs)
        resumeJobs = null
        leaveRoom()
        transfer?.abort()
        transfer = null
        stopPlayback()
        break
    case 's:stop-playback':
        stopPlayback()
        break
    case 's:download': {
        const mime = {__proto__:null,md:'text/markdown',html:'text/html',vtt:'text/vtt',csv:'text/csv',srt:'application/x-subrip',txt:'text/plain'}[effect.ext]
        if (!mime) return
        const anchor = document.createElement('a')
        anchor.href = URL.createObjectURL(new Blob([effect.data],{type:mime+';charset=utf-8'}))
        anchor.download = 'PWQ-transcript.'+effect.ext
        anchor.click()
        setTimeout(()=>URL.revokeObjectURL(anchor.href),30000)
        break
    }
    case 's:play': {
        stopPlayback()
        const audio = player = new Audio()
        audio.volume = effect.volume / 100
        audio.defaultPlaybackRate = audio.playbackRate = effect.rate / 100
        const report = () => {
            if (player !== audio) return
            send('s:progress',JSON.stringify({
                upload:effect.upload,at:audio.currentTime,total:audio.duration,paused:audio.paused
            }))
            wave?.draw()
        }
        audio.ontimeupdate = audio.onpause = audio.onplay = audio.ondurationchange = report
        audio.src = mount+'/api/v1'+effect.path+'?upload_id='+encodeURIComponent(effect.upload)
        audio.currentTime = effect.at / 1000
        try {
            await audio.play()
            if (player===audio) wave=observeWave(audio)
        } catch { if (player===audio) {stopPlayback();send('s:media-error','')} }
        break
    }
    case 's:restart':
    case 's:toggle': {
        const audio=player
        if (!audio) return
        if (effect.kind==='s:restart') audio.currentTime=0
        if (audio.paused) {
            try { await audio.play() }
            catch { if (player===audio) {stopPlayback();send('s:media-error','')} }
        } else if (effect.kind==='s:toggle') audio.pause()
        break
    }
    case 's:rate':
        if (player) player.playbackRate = effect.value / 100
        break
    case 's:volume':
        if (player) player.volume = effect.value / 100
        break
    case 's:seek':
        if (player) player.currentTime = Math.max(0,Number(effect.at)||0)
        break
    case 's:upload': {
        transfer?.abort()
        const controller = transfer = new AbortController()
        const picker = document.createElement('input')
        picker.type = 'file'
        picker.accept = 'audio/*'
        picker.onchange = async () => {
            const file = picker.files[0]
            if (!file || transfer !== controller) return
            const type = file.type.replace('x-wav','wav').replace('x-aiff','aiff')
            try {
                if (!file.size || !type.startsWith('audio/')) throw Error()
                for(let start=0; start<file.size;) {
                    const end=Math.min(file.size,start+4*1024*1024)
                    const r=await fetch(mount+'/api/v1'+effect.path,{
                        method:'PUT',mode:'same-origin',cache:'no-store',redirect:'error',
                        signal:controller.signal,body:file.slice(start,end),
                        headers:{
                            ...(token ? {Authorization:'Bearer '+token} : {}),
                            ...(effect.previous ? {'If-Match':'"'+effect.previous+'"'} : {'If-None-Match':'*'}),
                            'Content-Range':'bytes '+start+'-'+(end-1)+'/'+file.size,
                            'Upload-Id':effect.upload,'Content-Type':type
                        }
                    })
                    if (!r.ok || (await r.json()).offset!==end) throw Error()
                    if (transfer!==controller) return
                    start=end
                    send('s:uploaded',String(Math.floor(100*end/file.size)))
                }
            } catch {
                if (transfer===controller) send('s:upload-error','')
            }
        }
        picker.click()
        break
    }
    }
}

// Microphone rooms use the same encrypted, resumable browser storage and
// worklet as the classic client. Consent and publication are Rust commands.
let room
function release(r) {
    const c = r.capture
    r.capture = null
    c?.stream?.getTracks().forEach(t=>t.stop())
    c?.context.close().catch(()=>{})
    c?.done?.()
}
function leaveRoom() {
    const r = room
    room = null
    if (!r) return
    clearInterval(r.timer)
    release(r)
    r.abort.abort()
    r.db?.close()
}
addEventListener('pagehide',leaveRoom)
async function monitor(effect,send,token) {
    leaveRoom()
    const r = room = {path:effect.path,abort:new AbortController(),last:performance.now()}
    const io = r.io = (await import('./microphone-io.js')).draftIO
    if (r!==room) return
    r.clock = new io.Clock()
    r.db = await io.database()
    if (r!==room) return r.db.close()
    await io.expire(r.db)
    if (r!==room) return
    r.refresh = async () => {
        if (r!==room) return
        if (r.capture && performance.now()-r.last>15000) {
            release(r)
            send('s:mic-error','')
        }
        if (r.checking) return
        r.checking = true
        try {
            const sent = performance.now()
            const response = await fetch(mount+'/api/v1'+r.path+'/microphone',{
                mode:'same-origin',redirect:'error',cache:'no-store',
                signal:AbortSignal.any([r.abort.signal,AbortSignal.timeout(8000)]),
                headers:{Authorization:'Bearer '+token}
            })
            if (r!==room) return
            if ([401,403,404].includes(response.status)) {
                leaveRoom()
                return send('s:mic-closed','')
            }
            if (!response.ok) return
            const data = await response.json()
            if (r!==room) return
            r.last = performance.now()
            if (data.room) r.clock.sample(data.now-data.opened,sent,r.last)
            const mine = data.participants?.find(p=>p.mine)
            if (mine) data.meta = await io.read(r.db,mine.id,-1)
            if (r===room) send('s:mic-status',JSON.stringify(data))
        } catch {
            if (r===room) send('s:mic-offline','')
        } finally { r.checking = false }
    }
    r.timer = setInterval(r.refresh,4000)
    await r.refresh()
}
async function record(r,effect,send) {
    if (!r.db || r.clock.offset===undefined || r.capture) throw Error()
    const c = r.capture = {context:new AudioContext({sampleRate:16000}),writes:Promise.resolve(),count:0}
    const current = ()=>r===room&&c===r.capture
    const fail = ()=>{ if(current()){ release(r); send('s:mic-error','') } }
    if (c.context.sampleRate!==16000) throw Error()
    await c.context.resume()
    await c.context.audioWorklet.addModule(mount+'/pcm.js')
    if (!current()) return
    c.key = await r.io.cryptoKey(effect.key)
    if (!current()) return
    const stream = await navigator.mediaDevices.getUserMedia({audio:{channelCount:1},video:false})
    if (!current()) return stream.getTracks().forEach(t=>t.stop())
    c.stream=stream
    stream.getAudioTracks()[0].onended=fail
    const expires=Date.now()+86400000
    r.clock.frame=undefined
    c.input=c.context.createMediaStreamSource(stream)
    c.node=new AudioWorkletNode(c.context,'pwq-microphone',{channelCount:1,channelCountMode:'explicit'})
    c.node.port.onmessage=event=>{
        if (!current()) return
        if (!event.data) return c.done?.()
        try {
            const n=c.count++,block=r.clock.align(event.data,performance.now())
            if (n-(c.meta?.count||0)>10) throw Error()
            c.writes=c.writes.then(async()=>{
                c.meta=await r.io.save(r.db,c.key,effect.id,n,block,c.meta,expires)
                if (current()) send('s:mic-time',String(c.meta.count))
            }).catch(fail)
        } catch { fail() }
    }
    c.input.connect(c.node).connect(c.context.destination)
}
async function stopRecording(r,send) {
    const c=r.capture
    if (c?.input) {
        c.input.disconnect()
        c.stream.getTracks().forEach(t=>t.stop())
        await new Promise(resolve=>{c.done=resolve;c.node.port.postMessage('flush');setTimeout(resolve,1000)})
    }
    if (room!==r || c!==r.capture) return
    release(r)
    await c?.writes
    if (room===r) send('s:mic-stopped','')
}
async function publishDraft(r,effect,send,token) {
    const {id,track}=effect
    const key=await r.io.cryptoKey(effect.key)
    const meta=await r.io.read(r.db,id,-1)
    const total=44+2*meta.end, url=mount+'/api/v1'+r.path+'/audio/'+encodeURIComponent(track)
    const request = (path,headers={},body)=>fetch(path,{
        mode:'same-origin',redirect:'error',cache:'no-store',method:body?'PUT':'GET',body,
        signal:r.abort.signal,headers:{Authorization:'Bearer '+token,...headers}
    })
    const progress=await request(url+'/uploads/'+encodeURIComponent(id))
    if (!progress.ok&&progress.status!==404) throw Error()
    let sent=progress.ok?(await progress.json()).offset:0
    const stream=r.io.wav(meta,async i=>{
        if (r!==room) throw Error()
        const row=await r.io.read(r.db,id,i)
        const pcm=await crypto.subtle.decrypt(r.io.params(row.iv,id,i,row.start),key,row.bytes)
        return {start:row.start,pcm}
    })
    let offset=0
    for await (const bytes of r.io.chunks(stream)) {
        if (r!==room) return
        const end=offset+bytes.length
        if (end>sent) {
            if (offset!==sent) throw Error()
            const response=await request(url,{
                'Content-Type':'audio/wav','Upload-Id':id,'If-None-Match':'*',
                'Content-Range':'bytes '+offset+'-'+(end-1)+'/'+total
            },bytes)
            if (!response.ok || (await response.json()).offset!==end) throw Error()
            sent=end
        }
        offset=end
    }
    if (r!==room || sent!==total) throw Error()
    await r.io.erase(r.db,id)
    if (r===room) send('s:mic-complete','')
}
async function microphoneIO(effect, send, token) {
    if (effect.kind==='s:mic-close') return leaveRoom()
    if (effect.kind==='s:mic-monitor') {
        try { await monitor(effect,send,token) }
        catch { if(room?.path===effect.path){leaveRoom();send('s:mic-closed','')} }
        return
    }
    const r=room
    if (!r || r.path!==effect.path) return
    try {
        switch(effect.kind){
        case 's:mic-refresh': await r.refresh?.(); break
        case 's:mic-start': await record(r,effect,send);break
        case 's:mic-stop': await stopRecording(r,send);break
        case 's:mic-publish': await publishDraft(r,effect,send,token);break
        case 's:mic-erase': await r.io.erase(r.db,effect.id);break
        case 's:mic-invite': await navigator.clipboard.writeText(location.origin+mount+'/#mic='+effect.link);break
        }
    } catch {
        if (room===r) {
            if (effect.kind==='s:mic-start'||effect.kind==='s:mic-stop') release(r)
            send('s:mic-error','')
        }
    }
}
