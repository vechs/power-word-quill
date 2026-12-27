// Real dialog focus, form submission, emoji rasterisation and audio events.
import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(ok,reason)=>{if(!ok)throw Error(reason)}
    const until=async(test,reason)=>{
        for(let i=0;i<250;i++){
            if(test())return
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
        throw Error(reason)
    }
    $('gate').hidden=true
    $('library').hidden=false
    workspace={id:uid(),user_id:uid(),role:'gm'}
    const campaign=uid()
    selected={id:campaign+'/'+uid(),campaign_id:campaign,access:{audio:true,copy:false}}
    const path=sessionPath(),page=$('view')
    let resolveTrack, plays=0, requests=0
    const line={id:uid(),notes:[],recording_offset_ms:1250,time:'10:42',speaker:'Robin',tag:'ic',text:'The ferry.',source:'Discord'}
    request=async url=>{
        requests++
        if(url===path+'/audio')return new Promise(resolve=>{resolveTrack=resolve})
        if(url!==path+'/audio/speaker/listen')throw Error('Wrong audio route')
    }
    transcript(page,{lines:[line]},path)
    check(requests===0,'Fetched without consent')
    const audio=page.querySelector('audio')
    audio.play=async()=>{plays++}
    const cue=page.querySelector('.cue')
    const old=cue.onclick()
    await until(()=>resolveTrack,'No track request')
    const id=selected.id
    selected.id=campaign+'/'+uid()
    resolveTrack([{track:'speaker',upload_id:'clip'}])
    await old
    check(plays===0 && requests===1,'Played after navigation')
    selected.id=id
    await cue.onclick()
    check(plays===1 && audio.src.endsWith('speaker?upload_id=clip') && audio.currentTime===1.25,'Recording offset')
    stopAudio()
    // A two-second mono PCM fixture exercises the actual browser media element.
    const wav=new DataView(new ArrayBuffer(32044))
    for(const [offset,str] of [[0,'RIFF'],[8,'WAVEfmt '],[36,'data']])
        Array.from(str).forEach((s,i)=>wav.setUint8(offset+i,s.charCodeAt(0)))
    for(const [offset,n] of [[4,32036],[16,16],[24,8000],[28,16000],[40,32000]])wav.setUint32(offset,n,true)
    for(const [offset,n] of [[20,1],[22,1],[32,2],[34,16]])wav.setUint16(offset,n,true)
    const media=el('audio')
    media.src=URL.createObjectURL(new Blob([wav],{type:'audio/wav'}))
    const bar=playbackBar(media,tr)
    page.replaceChildren(bar)
    const play=bar.querySelector('.pwq-play'),seek=bar.querySelector('.pwq-seek')
    await play.onclick()
    check(!media.paused && !media.controls && !seek.disabled,'Native controls or play failed')
    await play.onclick()
    seek.value='1.2'
    seek.oninput()
    bar.querySelector('.pwq-speed button:last-child').click()
    bar.querySelector('.pwq-sound button').click()
    check(media.paused && media.muted && media.playbackRate===1.25 && media.currentTime===1.2,'Toolbar state')
    check(bar.scrollWidth<=bar.clientWidth+1,'Player overflows')
    URL.revokeObjectURL(media.src)

    const posts=[],images=[],writes=[]
    request=async(url,method='GET',payload)=>{
        if(url.includes('/members?'))return []
        if(url.endsWith('/emojis'))return images
        if(url.endsWith('/emojis/star')){
            if(method==='PUT')images.push({name:'star',png:payload.png})
            else images.pop()
            return
        }
        if(method==='GET')return {comments:posts,total:posts.length,reactions:[]}
        writes.push(payload)
        if(url.includes('/comments/'))posts.push({...payload,id:uid(),seq:posts.length+1,created_at:new Date().toISOString()})
        else posts[0].reactions=[{emoji:payload.emoji,mine:true,count:1}]
    }
    await openDiscussion(materialsPath(),{id:uid(),title:'Beacon',version:2})
    const draft=$('draft'),field=draft.querySelector('textarea')
    field.value='First'
    const enter=(shiftKey,isComposing=false)=>field.dispatchEvent(new KeyboardEvent('keydown',
        {key:'Enter',bubbles:true,cancelable:true,shiftKey,isComposing}))
    check(enter(true) && enter(false,true) && writes.length===0,'Newline or composition submitted')
    check(!enter(false),'Enter missed')
    await until(()=>!field.readOnly && posts.length===1,'Post')
    const chord=draft.querySelector('select:last-of-type')
    chord.selectedIndex=1
    chord.onchange()
    field.value='A draft'
    check(enter(false),'Inverted newline')
    const open=async()=>{
        draft.querySelector('article .reaction-row button:last-child').click()
        await until(()=>document.querySelector('.emoji-picker[open]'),'Picker')
        return document.querySelector('.emoji-picker[open]')
    }
    let picker=await open()
    picker.querySelector('input').value='👩🏽‍🚀'
    picker.querySelector('.primary').click()
    await until(()=>!field.readOnly && writes.length===2,'Emoji write')
    check(writes[1].comment_id===posts[0].id && writes[1].emoji==='👩🏽‍🚀','Wrong post target')
    picker=await open()
    const upload=picker.querySelector('form')
    const file=upload.querySelector('[type=file]')
    const canvas=el('canvas')
    const data=new DataTransfer()
    data.items.add(new File([await new Promise(resolve=>canvas.toBlob(resolve))],'star.png',{type:'image/png'}))
    file.files=data.files
    upload.querySelector('input:not([type=file])').value='star'
    upload.requestSubmit()
    await until(()=>picker.querySelector('.emoji-image'),'Image upload')
    picker.querySelector('.emoji-image').click()
    await until(()=>draft.querySelector('article .emoji-image'),'Campaign emoji')
    check(field.value==='A draft','Lost draft')
    picker=await open()
    await until(()=>picker.querySelector('.emoji-chip'),'Management')
    picker.querySelector('.emoji-chip button:last-child').click()
    await until(()=>document.querySelector('.pwq-confirm[open]'),'Confirm modal')
    document.querySelector('.pwq-confirm button:not(.primary)').click()
    await until(()=>!document.querySelector('.pwq-confirm'),'Cancel')
    check(picker.open && images.length===1 && field.value==='A draft','Cancel changed state')
    picker.close()
    check(!enter(true),'Shift+Enter missed')
    await until(()=>posts.length===2,'Reversed submission')
}

await checkBrowser('Playback and discussion',probe,{options:['--window-size=390,740','--autoplay-policy=no-user-gesture-required']})
