// Browser primitives only. The portable controller owns selected tracks,
// playback grants, positions, transport commands and submission decisions.
const mount = globalThis.document?.body?.dataset?.base || ''
let player, waitingTimer, transfer, wave, detail, rangeFrame, rangeEnd
globalThis.pwqAudioWindow=()=>detail?.attach()
function clearRange(){
    clip?.abort()
    if (rangeFrame != null) cancelAnimationFrame(rangeFrame)
    rangeFrame = null
    rangeEnd = null
}

// Observe the playing element only. No second download, microphone request,
// or rerouting of playback through a potentially suspended audio context.
function observeWave(audio) {
    let context
    try {
        const capture = audio.captureStream || audio.mozCaptureStream
        if (!capture || !document.querySelector('.audio-wave:not(.audio-overview,.windowed)')) return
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
                const host = document.querySelector('.audio-wave:not(.audio-overview,.windowed)')
                if (!host) return
                analyser.getByteTimeDomainData(samples)
                path.setAttribute('d', 'M'+Array.from(samples,(v,i)=>i+' '+(v/4)).join(' L'))
                host.replaceChildren(svg)
            },
            close() { context.close().catch(()=>{}) }
        }
    } catch { context?.close().catch(()=>{}) }
}

// pause() can reject a pending play() before its first frame. A newer
// resume on the same element also supersedes that pending attempt.
let playAttempt = 0
async function playCurrent(audio) {
    const attempt = ++playAttempt
    try {
        await audio.play()
        if (player === audio && attempt === playAttempt && !wave) wave = observeWave(audio)
    } catch (error) {
        if (player !== audio || attempt !== playAttempt) return
        if (error?.name === 'AbortError' && audio.paused && !audio.error) return
        audio.onerror?.()
    }
}

function stopPlayback() {
    clearRange()
    clearTimeout(waitingTimer)
    const previous = player
    player = null
    detail?.close()
    detail=null
    wave?.close()
    wave = null
    previous?.pause()
    previous?.removeAttribute('src')
    previous?.load()
}

// Keep the selected File and the optimistic write condition in this picker
// only. Never re-open a file or resume across sign-out or campaign changes.
async function sendChunk(url,headers,body,start,end,size,signal) {
    const common={mode:'same-origin',cache:'no-store',redirect:'error',signal}
    const accepted=receipt=>receipt.size===size && receipt.offset===end && receipt.complete===(end===size)
    for (let attempt=0;attempt<3;attempt++) {
        signal.throwIfAborted()
        const put=await fetch(url,{...common,method:'PUT',headers,body}).catch(()=>null)
        if (put?.ok) {
            if (accepted(await put.json())) return
            throw Error()
        }
        if (put && ![408,502,503,504].includes(put.status)) throw Error()
        signal.throwIfAborted()
        await new Promise(resolve=>setTimeout(resolve,500*(attempt+1)))
        signal.throwIfAborted()
        const progress=await fetch(url+'/uploads/'+encodeURIComponent(headers['Upload-Id']),{
            ...common,headers:headers.Authorization?{Authorization:headers.Authorization}:{}
        })
        if (progress.status===404 && start===0) continue
        if (!progress.ok) throw Error()
        const state=await progress.json()
        if (accepted(state)) return
        if (state.offset!==start || state.size!==size || state.complete!==false) throw Error()
    }
    throw Error()
}

// Read a byte range from the currently playing PCM WAV. Never download or
// decode the entire recording. Validate both ranges against the same upload.
let clip
async function openWav(audio, effect, token, signal) {
    const {upload, size} = effect
    const url = new URL(audio.src)
    if (!token || url.origin!==location.origin || url.pathname!==mount+'/api/v1'+effect.path || url.searchParams.get('upload_id')!==upload ||
        !Number.isSafeInteger(size) || size<=44) throw Error()
    async function read(offset, length, signal) {
        signal.throwIfAborted()
        const last = offset + length - 1
        if (length<1 || length>16*1024*1024 || last>=size) throw Error()
        const response = await fetch(url, {
            mode:'same-origin', credentials:'omit', cache:'no-store', redirect:'error', signal,
            headers:{ Authorization:'Bearer '+token, Range:'bytes='+offset+'-'+last, 'If-Match':'"'+upload+'"' }
        })
        if (response.status!==206 || response.headers.get('ETag')!=='"'+upload+'"' ||
            response.headers.get('Content-Range')!=='bytes '+offset+'-'+last+'/'+size ||
            Number(response.headers.get('Content-Length'))!==length ||
            response.headers.get('Content-Type')!=='audio/wav') throw Error()
        const buffer = new Uint8Array(length)
        let received = 0
        const reader = response.body.getReader()
        for (;;) {
            const {done,value} = await reader.read()
            if (done) break
            buffer.set(value,received)
            received+=value.byteLength
        }
        if (received!==length) throw Error()
        return buffer
    }
    // Rebuild the header to avoid copying metadata or trailing chunks.
    const prefix = await read(0,Math.min(65536,size),signal)
    const view = new DataView(prefix.buffer)
    const tag = i=>String.fromCharCode(...prefix.subarray(i,i+4))
    if(tag(0)!=='RIFF' || tag(8)!=='WAVE')throw Error()
    let format, offset, bytes
    for(let i=12;i+8<=prefix.length;){
        const length=view.getUint32(i+4,true)
        if(i+8+length>size)throw Error()
        if(tag(i)==='fmt ' && length>=16)format=i+8
        if(tag(i)==='data'){offset=i+8;bytes=length;break}
        i+=8+length+length%2
    }
    if(!format || !bytes || view.getUint16(format,true)!==1)throw Error()
    const rate=view.getUint32(format+4,true), frame=view.getUint16(format+12,true)
    const channels=view.getUint16(format+2,true), bits=view.getUint16(format+14,true)
    if(![16,24,32].includes(bits) || channels<1 || channels>2 || rate<8000 || rate>192000 ||
        frame!==channels*bits/8 || view.getUint32(format+8,true)!==rate*frame || bytes%frame)throw Error()
    return {prefix,format,rate,frame,bits,offset,bytes,read}
}

async function wavSelection(audio, effect, token, signal) {
    const {start,end}=effect
    if(![start,end].every(Number.isSafeInteger) || start<0 || end<=start)throw Error()
    const {prefix,format,rate,frame,offset,bytes,read}=await openWav(audio,effect,token,signal)
    const from=Math.round(start*rate/1000)*frame
    const to=Math.min(bytes,Math.round(end*rate/1000)*frame)
    const samples=await read(offset+from,to-from,signal)
    const padding=samples.length%2
    const header=new Uint8Array(44)
    const result=new DataView(header.buffer)
    header.set(new TextEncoder().encode('RIFF    WAVEfmt '))
    header.set(prefix.subarray(format,format+16),20)
    header.set(new TextEncoder().encode('data'),36)
    result.setUint32(4,36+samples.length+padding,true)
    result.setUint32(16,16,true)
    result.setUint32(40,samples.length,true)
    return new Blob([header,samples,new Uint8Array(padding)],{type:'audio/wav'})
}

// Native scrolling moves a time window independently of the transport. Keep
// only the visible PCM tiles and a small neighbour cache, never a full-size
// decoded recording or an SVG as wide as the entire session.
function waveformWindow(audio,effect,token) {
    let host,strip,observer,timer,request,wav,pending,broken=false
    let left=0,follow=true,pointer
    const tiles=new Map()
    const span=Math.min(audio.duration,effect.window)
    function unmount(){
        observer?.disconnect()
        request?.abort()
        clearTimeout(timer)
        host=null
        strip=null
        pointer=null
    }
    function followTime(force=false) {
        if(force)follow=true
        if(!host || !follow || pointer)return
        const width=host.clientWidth, pos=audio.currentTime/audio.duration*strip.offsetWidth
        if(pos<host.scrollLeft || pos>=host.scrollLeft+width-1)
            host.scrollLeft=Math.max(0,pos-width*.15)
    }
    function resize(){
        if(!host || !host.clientWidth)return
        const width=host.clientWidth
        // Even a very long recording must fit the browser layout engine.
        strip.style.width=Math.min(8_000_000, width*audio.duration/span)+'px'
        host.scrollLeft=left*strip.offsetWidth
        followTime()
        schedule()
    }
    function schedule(){
        if(!host?.clientWidth || !strip?.offsetWidth)return
        left=host.scrollLeft/strip.offsetWidth
        clearTimeout(timer)
        timer=setTimeout(paint,125)
    }
    function fallback() {
        broken=true
        if(host){
            host.classList.remove('windowed')
            host.replaceChildren(...strip.querySelectorAll('.audio-marked,.audio-playhead'))
            host.removeAttribute('role')
            host.removeAttribute('tabindex')
            host.removeAttribute('aria-label')
            if(pending)host.prepend(pending)
            else if(!wave && player===audio)wave=observeWave(audio)
        }
        unmount()
    }
    async function paint(){
        if(!host?.isConnected || !host.clientWidth || audio!==player)return
        if(request && !request.signal.aborted)return
        const origin=left
        const controller=request=new AbortController()
        const {signal}=controller
        try {
            wav??=await openWav(audio,effect,token,signal)
            signal.throwIfAborted()
            const {offset,bytes,rate,frame,bits,read}=wav
            const duration=bytes/frame/rate
            if(Math.abs(duration-audio.duration)>.1)throw Error()
            // A tile spans one viewport. Split high-rate stereo sources into
            // smaller tiles to stay within the validated byte-range limit.
            const frames=Math.min(Math.ceil(rate*span),Math.floor(4*1024*1024/frame))
            const count=bytes/frame
            const first=Math.floor(left*count/frames)
            const end=Math.min(count,Math.ceil((left+host.clientWidth/strip.offsetWidth)*count))
            for(const [index,tile] of tiles) {
                if(index<first-1 || index>Math.ceil(end/frames)){
                    tile.remove()
                    tiles.delete(index)
                }
            }
            for(let i=first;i*frames<end;i++){
                if(tiles.has(i))continue
                const start=i*frames,length=Math.min(frames,count-start)
                const data=await read(offset+start*frame,length*frame,signal)
                signal.throwIfAborted()
                if(!host.isConnected || audio!==player || left!==origin)return
                const tile=peakTile(data,bits,Math.ceil(256*length/(span*rate)))
                tile.style.left=(100*start/count)+'%'
                tile.style.width=(100*length/count)+'%'
                strip.prepend(tile)
                tiles.set(i,tile)
            }
        } catch {
            if(!signal.aborted)fallback()
        } finally {
            if(controller===request){
                request=null
                if(host && left!==origin)schedule()
            }
        }
    }
    function attach(){
        const target=document.querySelector('.audio-player .audio-detail')
        if(target===host)return
        unmount()
        if(!target || broken || !Number.isFinite(span) || span<=0)return
        const seek=target.closest('.audio-player').querySelector('.pwq-seek')
        if(!seek || seek.disabled)return
        host=target
        pending=host.querySelector('svg')
        strip=document.createElement('span')
        strip.className='wave-strip'
        strip.append(...tiles.values(),...host.querySelectorAll('.audio-marked,.audio-playhead'))
        host.replaceChildren(strip)
        host.classList.add('windowed')
        host.tabIndex=0
        host.setAttribute('role','group')
        host.setAttribute('aria-label',seek.getAttribute('aria-label'))
        host.addEventListener('scroll',()=>{if(target===host)schedule()})
        host.addEventListener('pointerdown',event=>{
            pointer={x:event.clientX,y:event.clientY}
            follow=false
        })
        host.addEventListener('pointercancel',()=>{pointer=null})
        host.addEventListener('pointerup',event=>{
            const down=pointer
            pointer=null
            if(!down || target!==host || event.button!==0 || Math.hypot(event.clientX-down.x,event.clientY-down.y)>6)return
            const rect=strip.getBoundingClientRect()
            seek.valueAsNumber=audio.duration*(event.clientX-rect.left)/rect.width
            seek.dispatchEvent(new Event('input',{bubbles:true}))
        })
        host.addEventListener('wheel',event=>{if(event.deltaX)follow=false},{passive:true})
        host.addEventListener('keydown',event=>{
            if(['ArrowLeft','ArrowRight','End','Home'].includes(event.key))follow=false
        })
        observer=new ResizeObserver(resize)
        observer.observe(host)
        resize()
    }
    return {attach,followTime,close:unmount}
}

// PCM samples are interleaved and little-endian. Pool both channels into
// the same bin, retaining the greatest excursion above or below zero.
function peakTile(bytes,bits,bins) {
    const step=bits/8, heights=new Uint8Array(bins)
    for(let i=step-1;i<bytes.length;i+=step){
        const bin=Math.floor(i/bytes.length*bins)
        const sample=bytes[i]
        heights[bin]=Math.max(heights[bin],sample>127?256-sample:sample)
    }
    const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
    svg.setAttribute('viewBox','0 0 '+bins+' 256')
    svg.setAttribute('preserveAspectRatio','none')
    svg.setAttribute('aria-hidden','true')
    const path=document.createElementNS(svg.namespaceURI,'path')
    path.setAttribute('d',Array.from(heights,(v,i)=>{
        const h=Math.max(3,v)
        return 'M'+(i+.5)+' '+(128-h)+'V'+(128+h)
    }).join(''))
    svg.append(path)
    return svg
}

function saveBlob(blob,name){
    const anchor = document.createElement('a')
    anchor.href = URL.createObjectURL(blob)
    anchor.download = name
    anchor.click()
    setTimeout(()=>URL.revokeObjectURL(anchor.href),30000)
}

export async function sessionEffect(effect, send, token) {
    if (effect.kind.startsWith("s:mic-")) return microphoneIO(effect,send,token)
    switch (effect.kind) {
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
        saveBlob(new Blob([effect.data],{type:mime+';charset=utf-8'}),'PWQ-transcript.'+effect.ext)
        break
    }
    case 's:clip': {
        clip?.abort()
        const controller=clip=new AbortController()
        const audio=player
        try {
            const file=await wavSelection(audio,effect,token,controller.signal)
            if (audio===player && !controller.signal.aborted)saveBlob(file,'PWQ-selection.wav')
        } catch {
            if (audio===player && !controller.signal.aborted)send('s:clip-error','')
        } finally {
            controller.abort()
            if(clip===controller)clip=null
        }
        break
    }
    case 's:play': {
        stopPlayback()
        const audio = player = new Audio()
        audio.volume = effect.volume / 100
        audio.defaultPlaybackRate = audio.playbackRate = effect.rate / 100
        let buffering=false
        const report = () => {
            if (player !== audio) return
            // Background tabs can suspend animation frames. Also bound playback
            // from timeupdate, without starting another download or timer.
            if (rangeEnd != null && audio.currentTime >= rangeEnd) {
                const end = rangeEnd
                clearRange()
                audio.pause()
                audio.currentTime=end
            }
            send('s:progress',JSON.stringify({
                upload:effect.upload,at:audio.currentTime,total:audio.duration,paused:audio.paused,buffering
            }))
            if(!detail && effect.window && Number.isFinite(audio.duration) && audio.duration>0){
                detail=waveformWindow(audio,effect,token)
                detail.attach()
            }
            detail?.followTime()
            wave?.draw()
        }
        // A seek also emits waiting. Keep the live range input mounted through
        // transient stalls and only announce sustained playback interruptions.
        audio.onwaiting = () => {
            if (player !== audio) return
            clearTimeout(waitingTimer)
            waitingTimer = setTimeout(() => {
                if (player === audio && !audio.paused && audio.readyState < 3) {
                    buffering = true
                    report()
                }
            }, 400)
        }
        audio.onplaying = audio.oncanplay = () => {
            if (player !== audio) return
            clearTimeout(waitingTimer)
            if (buffering) {
                buffering = false
                report()
            }
        }
        audio.onerror = () => {
            if(player===audio){stopPlayback();send('s:media-error',effect.upload)}
        }
        audio.onseeking = () => {if(player===audio)detail?.followTime(true)}
        audio.onpause = () => { buffering = false; report() }
        audio.ontimeupdate = audio.onplay = audio.ondurationchange = report
        audio.src = mount+'/api/v1'+effect.path+'?upload_id='+encodeURIComponent(effect.upload)
        audio.currentTime = effect.at / 1000
        await playCurrent(audio)
        break
    }
    case 's:clear-range':
        clearRange()
        break
    case 's:play-range': {
        const audio=player
        if (!audio || !(effect.at >= 0 && effect.end > effect.at && effect.end <= audio.duration)) return
        clearRange()
        rangeEnd=effect.end
        audio.currentTime=effect.at
        const check=()=>{
            if (player!==audio || audio.paused) return
            if (audio.currentTime >= effect.end) {
                clearRange()
                audio.pause()
                audio.currentTime=effect.end
            } else rangeFrame=requestAnimationFrame(check)
        }
        rangeFrame=requestAnimationFrame(check)
        await playCurrent(audio)
        break
    }
    case 's:restart':
    case 's:toggle': {
        clearRange()
        const audio=player
        if (!audio) return
        if (effect.kind==='s:restart') audio.currentTime=0
        if (audio.paused) {
            detail?.followTime(true)
            await playCurrent(audio)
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
        clearRange()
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
                send('s:uploaded','0')
                for(let start=0; start<file.size;) {
                    const end=Math.min(file.size,start+4*1024*1024)
                    const headers={
                        ...(token ? {Authorization:'Bearer '+token} : {}),
                        ...(effect.previous ? {'If-Match':'"'+effect.previous+'"'} : {'If-None-Match':'*'}),
                        'Content-Range':'bytes '+start+'-'+(end-1)+'/'+file.size,
                        'Upload-Id':effect.upload,'Content-Type':type
                    }
                    await sendChunk(mount+'/api/v1'+effect.path,headers,file.slice(start,end),
                        start,end,file.size,controller.signal)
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
