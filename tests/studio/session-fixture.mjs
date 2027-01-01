// Shared disposable campaign and generated PCM recording for portal checks.
import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'

function recording(pulses,seconds){
    const wav=Buffer.alloc(44+seconds*32000)
    wav.write('RIFF')
    wav.writeUInt32LE(wav.length-8,4)
    wav.write('WAVEfmt ',8)
    wav.writeUInt32LE(16,16)
    wav.writeUInt16LE(1,20)
    wav.writeUInt16LE(1,22)
    wav.writeUInt32LE(16000,24)
    wav.writeUInt32LE(32000,28)
    wav.writeUInt16LE(2,32)
    wav.writeUInt16LE(16,34)
    wav.write('data',36)
    wav.writeUInt32LE(wav.length-44,40)
    if(pulses){
        // Synthetic bursts of varying lengths, with exact gaps for peak checks.
        for(let sample=0;sample<seconds*16000;sample++){
            const t=sample/16000
            if(t%5>=4)continue
            const envelope=Math.abs(Math.sin(t*2.1)*Math.cos(t*7.5))
            wav.writeInt16LE(Math.round(25000*envelope*Math.sin(t*440*Math.PI)),44+2*sample)
        }
    }
    return wav
}

export async function seed(origin,password,recordings=['microphone'],duration_ms,{pulses=false,seconds=30,lineCount=1}={}){
    const base=origin+'api/v1'
    const request=async(path,method='GET',body,token)=>{
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const result=await fetch(base+path,{method,headers,body:JSON.stringify(body)})
        assert(result.ok,path+' '+result.status)
        return result.json()
    }
    const {token}=await request('/login','POST',{username:'admin',password})
    const [workspace]=await request('/workspaces','GET',undefined,token)
    const path='/workspaces/'+workspace.id, campaign=id(), session=id()
    await request(path+'/publish','PUT',{
        campaign_id:campaign,id:session,campaign:'Coast',name:'Beacon',live:false,
        revision:'1',operation_id:id(),base:0,references:[],
        lines:Array.from({length:lineCount},(_,i)=>({id:id(),speaker:i%2?'Sam':'Alex',source:'Microphone',time:'19:00:00',notes:[],
            text:lineCount===1?'Two bells.':`Signal ${i+1} from the lighthouse.`,duration_ms,tag:'ic',actor:'Mara',recording_offset_ms:0}))
    },token)
    const wav=recording(pulses,seconds)
    for(const track of recordings){
        const result=await fetch(base+path+'/sessions/'+campaign+'/'+session+'/audio/'+track,{
            method:'PUT',body:wav,headers:{Authorization:'Bearer '+token,'Upload-Id':id(),
                'Content-Range':'bytes 0-'+(wav.length-1)+'/'+wav.length,'Content-Type':'audio/wav'}
        })
        assert(result.ok,'Recording '+result.status)
    }
    // The fixture has no registered worker or model provider. Queue one local
    // synthetic job only on explicit request to exercise change notifications.
    return () => request(path+'/sessions/'+campaign+'/'+session+'/jobs','POST',{
        operation_id:id(),kind:'llm',version:1,prompt:'Summarise the crossing.'
    },token)
}
