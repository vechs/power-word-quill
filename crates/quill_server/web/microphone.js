import {draftIO} from './microphone-io.js'
export {Clock,header,wav,chunks} from './microphone-io.js'

const {RATE,database,expire,read,erase,cryptoKey,params,save,Clock,wav,chunks}=draftIO

let dismiss
export function leave(){dismiss?.()}
export async function show({path,title,request,button,el,ask,expected,valid,refresh}){
    leave()
    if(!valid())return
    const mount=document.body.dataset.base || ''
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
            await c.context.audioWorklet.addModule(mount+'/pcm.js')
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
            },'primary'):el('p','Ask the campaign owner to open a room.'))
            return
        }
        const take=mine()
        const meta=take&&await read(db,take.id,-1)
        if(!active())return
        controls.replaceChildren()
        if(data.host&&!capture){
            const link=el('input')
            link.readOnly=true
            link.value=location.origin+mount+'/#mic='+path.split('/').filter((_,i)=>[2,4,5].includes(i)).join('/')+'/'+room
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
