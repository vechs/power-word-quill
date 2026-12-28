// One room clock, one draft per consenting participant. Only the staged WAV
// traverses the recording endpoint, after the participant explicitly shares it.
const RATE=16000, LIMIT=RATE*86400, CHUNK=4*1024*1024
export class Clock {
    sample(server, sent, received){
        const rtt=received-sent
        if(rtt<0||rtt>2000||!Number.isFinite(server))return
        if(this.best===undefined||rtt<=this.best||received-this.last>30000){
            this.offset=server-(sent+received)/2
            this.best=rtt
            this.last=received
        }
    }
    // Small rate corrections follow clock drift. A long interruption inserts
    // silence rather than shifting all subsequent speech earlier.
    align(samples, received){
        const end=Math.round((received+this.offset)*RATE/1000)
        if(!Number.isSafeInteger(end)||end>LIMIT)throw Error('Check the room clock.')
        const expected=end-samples.length
        const gap=this.frame===undefined?0:expected-this.frame
        const start=this.frame===undefined||gap>RATE*0.75?Math.max(0,expected):this.frame
        const adjust=Math.abs(gap)>RATE*0.75?0:Math.round(Math.max(-32,Math.min(32,gap/20)))
        const count=Math.max(1,samples.length+adjust)
        const pcm=new Int16Array(count)
        for(let i=0;i<count;i++){
            const at=i*samples.length/count, j=Math.floor(at)
            pcm[i]=Math.round(samples[j]+(at-j)*((samples[j+1]??samples[j])-samples[j]))
        }
        this.frame=start+count
        return {start,pcm}
    }
}

export function header(frames){
    if(!Number.isSafeInteger(frames)||frames<1||frames>LIMIT)throw Error('Invalid recording length.')
    const bytes=new Uint8Array(44), v=new DataView(bytes.buffer)
    for(const [at,text] of [[0,'RIFF'],[8,'WAVEfmt '],[36,'data']])bytes.set(new TextEncoder().encode(text),at)
    for(const [i,n] of [[4,36+frames*2],[16,16],[24,RATE],[28,RATE*2],[40,frames*2]])v.setUint32(i,n,true)
    for(const [i,n] of [[20,1],[22,1],[32,2],[34,16]])v.setUint16(i,n,true)
    return bytes
}

function database(){
    return new Promise((resolve,reject)=>{
        const job=indexedDB.open('pwq-microphone',1)
        job.onupgradeneeded=()=>job.result.createObjectStore('pcm')
        job.onsuccess=()=>resolve(job.result)
        job.onerror=()=>reject(Error('Local storage is unavailable.'))
    })
}
function transaction(db,write,op){
    return new Promise((resolve,reject)=>{
        const tx=db.transaction('pcm',write?'readwrite':'readonly')
        const result=op(tx.objectStore('pcm'))
        tx.oncomplete=()=>resolve(result?.result)
        tx.onabort=()=>reject(Error('Draft storage failed. Check available space.'))
    })
}
async function expire(db){
    await transaction(db,true,store=>{
        const cursor=store.openCursor()
        cursor.onsuccess=()=>{
            const row=cursor.result
            if(!row)return
            const [id,n]=row.key
            if(n===-1 && row.value.expires<Date.now())store.delete(IDBKeyRange.bound([id,-1],[id,LIMIT]))
            row.continue([id,LIMIT+1])
        }
    })
}
const read=(db,id,n)=>transaction(db,false,store=>store.get([id,n]))
const erase=(db,id)=>transaction(db,true,store=>store.delete(IDBKeyRange.bound([id,-1],[id,LIMIT])))
const cryptoKey=secret=>crypto.subtle.importKey('raw',Uint8Array.from(atob(secret),v=>v.charCodeAt(0)),'AES-GCM',false,['encrypt','decrypt'])
const params=(iv,id,n,start)=>({name:'AES-GCM',iv,additionalData:new TextEncoder().encode([id,n,start].join('/'))})
async function save(db,key,id,n,block,meta,expires){
    const {pcm,start}=block
    const iv=crypto.getRandomValues(new Uint8Array(12))
    const bytes=await crypto.subtle.encrypt(params(iv,id,n,start),key,pcm)
    const next={expires,first:meta?.first??start,end:start+pcm.length,count:n+1,gaps:(meta?.gaps||0)+(n&&start>meta.end?1:0)}
    await transaction(db,true,store=>{
        store.add({iv,start,bytes},[id,n])
        store.put(next,[id,-1])
    })
    return next
}

// Generate deterministic chunk boundaries on retry, including initial padding.
// Only one output chunk and one decrypted block need to be in memory.
export async function* wav(meta,load){
    let frame=0
    yield header(meta.end)
    for(let i=0;i<meta.count;i++){
        const {start,pcm}=await load(i)
        if(!Number.isSafeInteger(start)||start<frame||start+pcm.byteLength/2>meta.end)throw Error('Invalid audio position.')
        while(frame<start){
            const n=Math.min(start-frame,CHUNK/2)
            yield new Uint8Array(n*2)
            frame+=n
        }
        yield new Uint8Array(pcm)
        frame+=pcm.byteLength/2
    }
    if(frame!==meta.end)throw Error('Incomplete local draft.')
}
export async function* chunks(source){
    let out=new Uint8Array(CHUNK), count=0
    for await(const data of source){
        for(let at=0;at<data.length;){
            const length=Math.min(out.length-count,data.length-at)
            out.set(data.subarray(at,at+length),count)
            at+=length
            count+=length
            if(count===CHUNK){
                yield out
                out=new Uint8Array(CHUNK)
                count=0
            }
        }
    }
    if(count)yield out.subarray(0,count)
}

let dismiss
export function leave(){dismiss?.()}
export async function show({path,title,request,button,el,ask,expected,valid,refresh}){
    leave()
    if(!valid())return
    const base=path+'/microphone'
    const dialog=el('dialog'), status=el('p',null,'kicker'), people=el('div'), controls=el('div'), error=el('p',null,'danger')
    dialog.setAttribute('aria-label','Microphone room')
    status.setAttribute('role','status')
    error.setAttribute('role','alert')
    const quit=button('Close',()=>dialog.close())
    dialog.append(el('h2','Microphone room'),el('p',title),status,error,controls,people,quit)
    document.body.append(dialog)
    dialog.showModal()
    const clock=new Clock()
    let room=expected, data, db, capture, timer, checking=false, waiting=false, lastContact=performance.now(), previous
    const active=()=>dialog.open&&valid()
    const ensure=()=>{if(!active())throw Error('Session changed.')}
    const call=(action,fields={})=>{ensure();return request(base+'/'+room,'POST',{action,...fields},{signal:AbortSignal.timeout(8000)})}
    const mine=()=>data?.participants?.find(p=>p.mine)
    const release=()=>{
        const c=capture
        capture=null
        if(!c)return
        c.stream?.getTracks().forEach(t=>t.stop())
        c.context?.close().catch(()=>{})
        c.done?.()
    }
    dismiss=()=>dialog.close()
    addEventListener('pagehide',closePage)
    function closePage(){release();dialog.close()}
    dialog.onclose=()=>{
        removeEventListener('pagehide',closePage)
        clearInterval(timer)
        release()
        dialog.remove()
        db?.close()
        if(dismiss===closeRoom)dismiss=null
    }
    const closeRoom=dismiss
    dialog.oncancel=e=>{if(capture||waiting)e.preventDefault()}
    function action(text,run,cls){
        return button(text,async()=>{
            if(waiting)return
            waiting=quit.disabled=true
            error.textContent=''
            try {ensure();await run()}
            catch(e){error.textContent=e.message}
            finally {waiting=quit.disabled=false;previous=null;await poll()}
        },cls)
    }
    function halt(reason){
        release()
        error.textContent=reason
        status.textContent='Microphone stopped'
        previous=null
    }
    async function record(label){
        if(!/^[a-zA-Z0-9_-]{1,24}$/.test(label))throw Error('Use 1–24 letters, numbers, underscores or hyphens.')
        if(clock.offset===undefined)throw Error('Waiting for a reliable clock sample.')
        const c={context:new AudioContext({sampleRate:RATE}),writes:Promise.resolve(),count:0}
        capture=c
        try{
            if(c.context.sampleRate!==RATE)throw Error('This browser does not support 16 kHz input.')
            await c.context.resume()
            await c.context.audioWorklet.addModule('/pcm.js')
            ensure()
            if(capture!==c)return
            const stream=await navigator.mediaDevices.getUserMedia({audio:{channelCount:1},video:false})
            if(!active()||capture!==c){stream.getTracks().forEach(t=>t.stop());return}
            c.stream=stream
            const take=await call('consent',{label,consent:true})
            c.key=await cryptoKey(take.key)
            if(!active()||capture!==c)return
            c.id=take.id
            c.expires=Date.now()+86400000
            clock.frame=undefined
            const node=c.node=new AudioWorkletNode(c.context,'pwq-microphone',{channelCount:1,channelCountMode:'explicit'})
            c.input=c.context.createMediaStreamSource(stream)
            node.port.onmessage=event=>{
                if(capture!==c)return
                if(!event.data){c.done?.();return}
                try{
                    const block=clock.align(event.data,performance.now()), n=c.count++
                    if(n-(c.meta?.count||0)>10)throw Error('Local storage is falling behind.')
                    c.writes=c.writes.then(async()=>{
                        c.meta=await save(db,c.key,c.id,n,block,c.meta,c.expires)
                        if(capture===c)status.textContent='● Recording · '+c.meta.count+' s · room offset '+(c.meta.first/RATE).toFixed(2)+' s'
                    }).catch(e=>{if(capture===c)halt(e.message)})
                }catch(e){halt(e.message)}
            }
            stream.getAudioTracks()[0].onended=()=>{if(capture===c)halt('Microphone disconnected. Recover the saved portion.') }
            c.input.connect(node).connect(c.context.destination)
            status.textContent='● Recording · saving on this browser'
            controls.replaceChildren(action('Stop microphone',stop,'primary'))
        }catch(e){release();throw e}
    }
    async function stop(){
        const c=capture
        if(!c)return
        c.input.disconnect()
        c.stream.getTracks().forEach(t=>t.stop())
        await new Promise(resolve=>{c.done=resolve;c.node.port.postMessage('flush');setTimeout(resolve,1000)})
        release()
        await c.writes
        await call('stop',{id:c.id})
    }
    async function upload(take,meta){
        const {id,track}=take
        if(!await ask('Upload this microphone recording, including nearby voices, to this session? Members with track access can play it.'))return
        const key=await cryptoKey((await call('stop',{id})).key)
        await call('approve',{id})
        const url=path+'/audio/'+track,total=44+meta.end*2
        let sent=0
        try{sent=(await request(url+'/uploads/'+id)).offset}
        catch(e){if(e.status!==404)throw e}
        const stream=wav(meta,async i=>{
            ensure()
            const row=await read(db,id,i)
            if(!row)throw Error('A local recording block is missing.')
            const pcm=await crypto.subtle.decrypt(params(row.iv,id,i,row.start),key,row.bytes)
            return {start:row.start,pcm}
        })
        let offset=0
        for await(const bytes of chunks(stream)){
            ensure()
            const end=offset+bytes.length
            if(end>sent){
                if(offset!==sent)throw Error('Server offset differs from this draft.')
                const reply=await request(url,'PUT',new Blob([bytes]),{headers:{
                    'Content-Type':'audio/wav','Upload-Id':id,'If-None-Match':'*',
                    'Content-Range':'bytes '+offset+'-'+(end-1)+'/'+total}})
                if(reply.offset!==end)throw Error('Check upload progress and retry.')
                sent=end
                status.textContent='Uploading · '+Math.round(100*sent/total)+'%'
            }
            offset=end
        }
        if(sent!==total)throw Error('Retry to finish this upload.')
        await erase(db,id)
        if(active())await refresh()
    }
    async function render(){
        if(!room){
            controls.replaceChildren(data.host?action('Open room for 24 hours',async()=>{
                room=(await request(base,'POST')).room
            },'primary'):el('p','Ask the owner or GM to open a room.'))
            return
        }
        const take=mine()
        const meta=take&&await read(db,take.id,-1)
        if(!active())return
        controls.replaceChildren()
        if(data.host&&!capture){
            const link=el('input')
            link.readOnly=true
            link.value=location.origin+'/#mic='+path.split('/').filter((_,i)=>[2,4,5].includes(i)).join('/')+'/'+room
            link.setAttribute('aria-label','Invitation link')
            controls.append(el('p','Invite editors with recording access. This link grants no access.'),link,
                action('Copy link',()=>navigator.clipboard.writeText(link.value)),
                action('Revoke room',async()=>{
                    if(!await ask('End the room for everyone? Unfinished drafts will be unrecoverable. Shared recordings remain.'))return
                    ensure()
                    await request(base+'/'+room,'DELETE')
                    dialog.close()
                }))
        }
        if(capture?.id){
            controls.append(action('Stop microphone',stop,'primary'))
            return
        }
        if(!take){
            const label=el('input'), consent=el('input'), agree=el('label')
            label.placeholder='Public track label'
            label.setAttribute('aria-label',label.placeholder)
            label.maxLength=24
            consent.type='checkbox'
            agree.append(consent,'I agree to record my microphone and have permission from everyone nearby.')
            controls.append(el('p','Others in the room see your track label and recording status. Audio stays encrypted on this browser until you upload it. Keep this window open.'),label,agree,
                action('Start microphone',async()=>{
                    if(!consent.checked)throw Error('Confirm consent before recording.')
                    await record(label.value.trim())
                },'primary'))
            return
        }
        if(take.state==='uploaded'){
            if(meta)await erase(db,take.id)
            controls.append(el('p','Shared with the session. Open Audio to play the track.'))
            return
        }
        if(meta)controls.append(el('p','Saved here · '+((meta.end-meta.first)/RATE).toFixed(1)+' s · room offset '+(meta.first/RATE).toFixed(2)+' s · '+meta.gaps+' gaps'),
            action('Upload saved audio',()=>upload(take,meta),'primary'))
        else controls.append(el('p','No audio saved here. Return to the original browser to stop recording or recover a draft.'))
        controls.append(action('Discard take',async()=>{
            if(!await ask('Discard this take, including any draft on another device?'))return
            await call('discard',{id:take.id})
            await erase(db,take.id)
        }))
    }
    async function poll(){
        if(!active()){dialog.close();return}
        if(checking||waiting)return
        checking=true
        try{
            const sent=performance.now()
            const next=await request(base,'GET',null,{signal:AbortSignal.timeout(8000)})
            if(!active()||waiting)return
            if(room&&room!==next.room){
                halt('This room has closed.')
                controls.replaceChildren()
                people.replaceChildren()
                if(mine())await erase(db,mine().id)
                return
            }
            data=next
            room=next.room
            if(room){
                clock.sample(data.now-data.opened,sent,performance.now())
                if(capture?.id)await call('tick',{id:capture.id})
                people.replaceChildren(el('h3','Participants'),...data.participants.map(p=>el('p',p.track.slice(8,-33)+' · '+p.state)))
            }
            lastContact=performance.now()
            if(!capture)status.textContent=room?'Room open · expires '+new Date(data.opened+86400000).toLocaleString():'No active room'
            const state=JSON.stringify([room,mine(),data.host,!!capture])
            if(previous!==state){await render();previous=state}
        }catch(e){
            if([401,403,404].includes(e.status)){halt(e.message);controls.replaceChildren();people.replaceChildren()}
            else error.textContent='Connection lost. Reconnecting… '+e.message
        }finally{checking=false}
    }
    try{
        db=await database()
        await expire(db)
        if(!active()){db.close();return}
        await poll()
        timer=setInterval(()=>{
            if(capture&&performance.now()-lastContact>15000)halt('Connection lost. Recover saved audio after reconnecting.')
            poll()
        },4000)
    }catch(e){error.textContent=e.message}
}

// Shared media and encrypted draft primitives. Importing these helpers never
// opens a room, starts a microphone or invokes the classic interface.
export const draftIO = {database, expire, read, erase, cryptoKey, params, save, Clock, wav, chunks}
