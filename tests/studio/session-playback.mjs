// A disposable, silent recording exercises actual same-origin media playback.
// No device permissions, real sessions or external application are required.
import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'

function silence(){
    const wav=Buffer.alloc(44+30*32000)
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
    return wav
}

async function seed(origin,password){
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
        lines:[{id:id(),speaker:'Alex',source:'Microphone',time:'19:00:00',notes:[],
            text:'Two bells.',tag:'ic',actor:'Mara',recording_offset_ms:0}]
    },token)
    const wav=silence()
    const result=await fetch(base+path+'/sessions/'+campaign+'/'+session+'/audio/microphone',{
        method:'PUT',body:wav,headers:{Authorization:'Bearer '+token,'Upload-Id':id(),
            'Content-Range':'bytes 0-'+(wav.length-1)+'/'+wav.length,'Content-Type':'audio/wav'}
    })
    assert(result.ok,'Recording '+result.status)
}

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password)
    for(const width of [1440,390])await withBrowser(origin,async host=>{
        const {call,click,evaluate,wait}=host
        await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:width<700})
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector("#pwq-reader form")
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await activate(host,'Sessions')
        await wait('document.querySelector(".audio-toggle")')
        const rect=cls=>evaluate(`(()=>{
            const r=document.querySelector("${cls}").getBoundingClientRect()
            return [r.left,r.width,r.y+r.height/2]
        })()`)
        const [left,w,y]=await rect('.audio-toggle')
        await click(left+w/2,y)
        await wait('document.querySelector(".audio-player [title=Restart]") && document.querySelector(".pwq-seek").value>0.5')
        await evaluate('window.originalSeek=document.querySelector(".pwq-seek");true')
        await wait('document.querySelector(".pwq-seek").value>1.4')
        assert(await evaluate('originalSeek===document.querySelector(".pwq-seek")'))
        for(const cls of ['.pwq-seek','.audio-volume']){
            const [start,length,top]=await rect(cls)
            const drag=(type,at)=>call('Input.dispatchMouseEvent',{type,x:start+length*at,y:top,
                button:'left',buttons:type==='mouseReleased'?0:1,clickCount:1})
            await drag('mousePressed',0.8)
            await drag('mouseMoved',0.5)
            await delay(300)
            await drag('mouseMoved',0.25)
            await drag('mouseReleased',0.25)
            await delay(100)
            const ratio=await evaluate(`(()=>{const el=document.querySelector("${cls}");return el.value/el.max})()`)
            assert(ratio>0.1 && ratio<0.5,cls+' ratio '+ratio)
        }
        assert(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
    })
})
