// Exercise the actual Jobs UI with synthetic speech, no browser or microphone.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const app=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')
function node(tag) {
    return {
        tag, isConnected:true,children:[],attributes:{},classList:{toggle(){}},
        append(...items){this.children.push(...items)},
        replaceChildren(...items){this.children=items},
        setAttribute(name,value){this.attributes[name]=value},
        play(){this.plays=(this.plays??0)+1},
        pause(){this.paused=true},
        removeAttribute(name){delete this[name]}
    }
}
function review(current_audio=true,grant=Promise.resolve()){
    const panel=node('section'), calls=[]
    const api=runInNewContext(app+`
        request=send
        ;({reviewSpeech,speechTime})
    `,{
        document:{getElementById:()=>({}),createElement:node},
        sessionStorage:{getItem:()=>null},
        URL,fetch:()=>Promise.resolve({ok:false}),
        send:async(...args)=>{calls.push(args); await grant}
    })
    assert.equal(api.speechTime(43512345),'12:05:12')
    const segments=Array.from({length:16},(_,i)=>({
        start_ms:i*1000,text:'Docked',words:[{start_ms:i*1000+250,text:'Docked',confidence:i===15?0.41:null}]
    }))
    const close=api.reviewSpeech(panel,'/session',{segments,track:'speaker',upload_id:'original',current_audio})
    const [audio,controls,,status,rows]=panel.children
    return {audio,calls,controls,status,rows,close}
}

test('review pages, filters, seeks the original upload and never writes to a transcript',async()=>{
    const {audio,calls,controls,status,rows,close}=review()
    const [previous,count,next,filter]=controls.children
    assert.equal(previous.disabled,true)
    assert.equal(count.textContent,'1–15 of 16')
    assert.equal(rows.children[0].children[1].children[0].title,'Docked · No confidence estimate · 00:00:00')
    await next.onclick()
    assert.equal(count.textContent,'16–16 of 16')
    await filter.onclick()
    assert.equal(count.textContent,'1–1 of 1')
    const [stamp,phrase]=rows.children[0].children
    await stamp.onclick()
    assert.equal(audio.src,'/api/v1/session/audio/speaker?upload_id=original')
    assert.equal(audio.currentTime,15)
    const word=phrase.children[0]
    assert.equal(word.className,'speech-word uncertain')
    await word.onclick()
    assert.equal(status.textContent,'Docked · 41% confidence · 00:00:15')
    assert.equal(audio.currentTime,15.25)
    assert.equal(audio.plays,2)
    assert.deepEqual(calls,[['/session/audio/speaker/listen','POST']])
    close()
    assert.equal(audio.paused,true)
    assert.equal(audio.src,undefined)
})

test('a replaced recording can no longer be played from a worker result',async()=>{
    const {rows,status,calls}=review(false)
    const [stamp,phrase]=rows.children[0].children
    assert.equal(stamp.disabled,true)
    await phrase.children[0].onclick()
    assert.equal(status.textContent,'Docked · No confidence estimate · 00:00:00')
    assert.deepEqual(calls,[])
})

test('closing a review cancels pending playback',async()=>{
    let resolve
    const promise=new Promise(done=>resolve=done)
    const {rows,calls,close,audio}=review(true,promise)
    const playing=rows.children[0].children[0].onclick()
    await Promise.resolve()
    assert.equal(calls.length,1)
    close()
    resolve()
    await playing
    assert.equal(audio.src,undefined)
    assert.equal(audio.plays,undefined)
})

test('targeted speech requests use millisecond ranges and local scheduling without leaking hidden fields',()=>{
    const spec=runInNewContext(app+'\n;jobSpec',{
        document:{getElementById:()=>({})},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false})
    })
    const track={track:'speaker',upload_id:'original'},date='2027-01-02T03:04'
    const speech=spec('rewhisper',7,track,'private','turbo','gpu','0.55','3',date)
    assert.deepEqual({...speech},{kind:'rewhisper',version:7,...track,start_ms:550,end_ms:3000,
        model:'turbo',compute:'gpu',not_before_ms:new Date(date).getTime()})
    assert.deepEqual({...spec('llm',7,track,'prompt','turbo','gpu','1','3','')},{kind:'llm',version:7,prompt:'prompt'})
    assert.throws(()=>spec('whisper',7,track,'','','','10','2',''))
})
