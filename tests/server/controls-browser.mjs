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
    workspace={id:uid(),user_id:uid(),role:'owner'}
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
    const turn=[line,{...line,id:uid(),text:'second',tag:'table'},{...line,id:uid(),source:'Foundry'},
        {...line,id:uid(),actor:'Captain'},{...line,id:uid(),speaker:'Bob'}]
    check(turnRows(turn,turn[1],false).length===1 && turnRows(turn,turn[1],true).length===2,'turn boundaries')
    check(!turnRows(turn,turn[2],true).length&&turnRows(turn,turn[3],true).length===1,'event or changed actor')
    check(sessionFile(turn,'srt')[0].includes('00:00:01,250 --> 00:00:03,250'),'subtitle uses recording time')
    check(sessionFile([{...line,text:'=1+1'}],'csv')[0].includes("'=1+1"),'formula cell')
    check(sessionFile(turn,'txt')[0].includes('Robin: second'),'text export')
    page.replaceChildren()
    const snap={lines:turn,version:1}
    transcript(page,snap,path)
    check(![...page.querySelectorAll('button')].some(b=>b.textContent==='Export'),'no copy grant')
    const beforeRefresh=refresh,beforeAsk=ask
    const changes=[]
    ask=async()=>true
    refresh=async()=>{page.replaceChildren();transcript(page,snap,path)}
    request=async(url,verb,body)=>{
        if(url!==path+'/edit'||verb!=='POST'||body.base!==snap.version)throw Error('Invalid edit request')
        changes.push(body.changes)
        return {version:++snap.version}
    }
    const cascade=[...page.querySelectorAll('button')].find(b=>b.textContent==='Cascade…')
    await cascade.onclick()
    const [turnField,tag]=$('draft').querySelectorAll('select')
    turnField.value='tag'
    turnField.onchange()
    tag.value='rules'
    tag.onchange()
    check($('draft').querySelector('output').textContent.startsWith('2'),'cascade preview count')
    await $('draft').onsubmit({preventDefault(){}})
    check(changes[0].length===2&&changes[0].every(x=>x.tag==='rules' && !x.text),'tag-only cascade')
    await page.querySelector('[data-undo-turn]').onclick()
    check(changes[1].map(x=>x.tag).join(',')==='ic,table','one click restores each original tag')
    await cascade.onclick()
    check(!$('popup').open,'stale turn control')
    // The language-model flow uses only dialogue explicitly selected by the editor.
    const evidence={id:id.split('/')[1],campaign_id:campaign,version:3,live:false,lines:[
        {...line,notes:[{text:'private note'}]},turn[1],turn[2],{...line,id:uid(),text:'ignored dialogue',tag:'rules'}]}
    selected.revision='3'
    page.replaceChildren()
    intelligenceButton(page,evidence,path)
    check(!page.querySelector('button'),'Intelligence requires copy access')
    selected.access.copy=true
    const many=Array.from({length:129},(_,i)=>({...line,id:uid(),text:'Line '+i}))
    intelligenceButton(page,{...evidence,lines:many},path)
    await page.querySelector('[data-focused-review]').onclick()
    const longForm=$('draft'), range=longForm.querySelectorAll('select')[2]
    check(range.options.length===3 && longForm.lastElementChild.disabled,'Long session silently truncated')
    range.selectedIndex=2
    range.onchange()
    check(longForm.querySelector('.evidence-row p').textContent==='Line 128' &&
        longForm.querySelectorAll('.evidence-row').length===1 && !longForm.lastElementChild.disabled,'Wrong time range')
    longForm.querySelector('input[value=rules]').click()
    check(longForm.lastElementChild.disabled && !longForm.querySelector('textarea').value,'Range authorisation survived filter change')
    $('popup').close()
    page.replaceChildren()
    intelligenceButton(page,evidence,path)
    await page.querySelector('[data-focused-review]').onclick()
    const rows=$('draft').querySelectorAll('input[type=checkbox]')
    const draftForm=$('draft'), menu=draftForm.querySelector('.classification-filter')
    const input=draftForm.querySelector('input[type=search]')
    const preview=()=>draftForm.querySelector('textarea').value
    const included=()=>draftForm.querySelectorAll('.evidence-row').length
    check(rows.length===6 && [...rows].every(b=>b.checked) && included()===3,'Default classifications or Foundry exclusion')
    menu.open=true
    check(menu.scrollWidth<=menu.clientWidth+1,'Filter overflows mobile screen')
    menu.querySelector('button:last-child').click()
    await until(()=>!preview(),'Clearing all classifications')
    check(draftForm.lastElementChild.disabled && !included(),'Empty filter can send')
    await menu.querySelector('button').onclick()
    menu.querySelector('input[value=rules]').click()
    check(included()===2 && !preview().includes('ignored dialogue'),'Exclude rules')
    input.value='SECOND'
    input.oninput()
    check(included()===1 && !preview().includes('The ferry.'),'Search failed to limit evidence')
    input.value=''
    input.oninput()
    check(!menu.querySelector('input[value=rules]').checked,'Search reset the filter')
    menu.open=false
    const sample=$('draft').querySelector('textarea').value
    check(sample.includes('second')&&!sample.includes(line.id)&&!sample.includes(line.time)&&!sample.includes('private note')&&
        !sample.includes('ignored dialogue'),'Sent extra context')
    const receipt={id:uid(),version:3,status:'completed'}
    let inference=0,approved
    request=async(url,verb,body)=>{
        if(url===path)return evidence
        if(url===path+'/jobs'){
            check(body.prompt===sample&&body.version===3&&body.operation_id&&body.kind==='llm','Prompt mismatch')
            inference++
            return {...receipt,status:'queued'}
        }
        if(url.startsWith(path+'/job-receipts/'))return receipt
        if(url===path+'/jobs/'+receipt.id+'?result=true')return {...receipt,result:'<b>Draft</b> [1]'}
        if(url.startsWith(materialsPath()+'/')&&verb==='PUT'){approved=body;return {}}
        throw Error('Wrong intelligence route')
    }
    const submit=()=>$('draft').onsubmit({preventDefault(){}})
    await submit()
    selected.access.copy=false
    await submit()
    check(!$('draft').querySelector('textarea').value.includes('<b>'),'Result after revocation')
    selected.access.copy=true
    await $('popup').reviewWake()
    check(inference===1&&!approved&&!$('draft').querySelector('b')&&$('draft').querySelector('textarea').value==='<b>Draft</b> [1]','Unexpected job or auto-save')
    $('draft').querySelector('textarea').value='Reviewed [2]'
    $('draft').querySelectorAll('select')[1].value=turn[1].id
    selected.revision='4'
    await submit()
    check(!approved,'Stale proposal')
    selected.revision='3'
    await submit()
    check(approved?.text==='Reviewed [2]'&&approved.line===turn[1].id&&approved.citation_lines.join()===line.id+','+turn[1].id&&approved.source_version===3&&
        approved.visibility==='private'&&approved.status==='unverified'&&approved.kind==='knowledge','Draft authority or citations')
    const runs=[]
    request=async(url,method,body)=>{
        check(url===path+'/intelligence','Unexpected review endpoint')
        if(method==='POST'){
            check(body.tags.length===5&&!body.tags.includes('rules')&&!body.include_previous&&body.location==='workspace','Review scope')
            check(!body.prompt&&!body.lines&&body.operation_id&&body.version===3,'Must send criteria only')
            runs.push({...body,id:uid(),status:'running',completed:2,total:3,drafts:[]})
            return runs[0]
        }
        return {version:3,runs:structuredClone(runs)}
    }
    await page.querySelector('button').onclick()
    const review=$('draft')
    check(review.querySelectorAll('input:checked').length===6,'Default all six classes')
    review.querySelector('input[value=rules]').click()
    await submit()
    check(review.querySelector('progress')?.value===2,'Progress after submission')
    runs[0].completed=3
    await $('popup').reviewWake()
    check(review.querySelector('progress')?.value===3 && runs.length===1,'Automatic review progress')
    $('popup').close()
    await page.querySelector('button').onclick()
    check(review.querySelector('progress')?.max===3&&runs.length===1,'Resume across dialog close')
    $('popup').close()
    ask=beforeAsk
    refresh=beforeRefresh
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
