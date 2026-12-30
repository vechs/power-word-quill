// Exercise real Jobs DOM updates and deliberately reorder synthetic replies.
import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(ok,reason)=>{if(!ok)throw Error(reason)}
    const query=selector=>$('view').querySelector(selector)
    const until=async(predicate,step)=>{
        for(let i=0;i<300;i++){
            if(predicate())return
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
        throw Error('Timed out: '+step)
    }
    $('gate').hidden=true
    $('library').hidden=false
    workspace={id:uid(),user_id:uid(),role:'editor'}
    const campaign=uid(),session=uid()
    selected={id:campaign+'/'+session,campaign_id:campaign,name:'Voyage',campaign:'Harbour',
        revision:'3',access:{revision:1,edit:true,copy:true,audio:true,transcript:true}}
    const published=structuredClone(selected)
    tab='Jobs'
    const speech={id:uid(),kind:'rewhisper',status:'completed',version:3,track:'speaker',
        upload_id:uid(),has_speech:true,diarise:true}
    const unrelated={id:uid(),kind:'llm',version:3,status:'queued'}
    const tracks=[{track:'speaker',upload_id:speech.upload_id}]
    const body='<b>Untrusted text</b>'
    const path=sessionPath()
    let checks=0, missing=false, wrong=false
    let history=[speech],refuse=false,wait,reads=0,submission,writes=0,interrupted=false,offline=false
    request=async(url,method='GET',payload)=>{
        if(url===path+'/jobs' && method==='POST'){
            writes++
            submission=payload
            if(interrupted==='invalid')throw Object.assign(Error('Invalid input'),{status:400})
            if(interrupted)throw Error('Lost reply')
            return {id:uid(),version:payload.version}
        }
        check(method==='GET','Unexpected write')
        if(url===path+'/job-receipts/'+submission?.operation_id){
            checks++
            if(offline)throw Error('Network down')
            if(missing)throw Object.assign(Error('Missing'),{status:404})
            return {id:uid(),version:wrong?2:3,status:'running'}
        }
        if(url===root()+'/catalog?view=true')return {sessions:[structuredClone(published)]}
        if(url===path+'?view=true' && tab==='Transcript')return {lines:[]}
        if(url===path+'/audio')return structuredClone(tracks)
        if(url===path+'/jobs?summary=true'){
            if(offline)throw Error('Network down')
            if(refuse)throw Object.assign(Error('Denied'),{status:403})
            if(wait)return new Promise(resolve=>{wait=resolve})
            return structuredClone(history)
        }
        if(url===path+'/jobs/'+speech.id+'?result=true'){
            reads++
            return {...speech,result:body}
        }
        if(url===path+'/jobs/'+speech.id){
            reads++
            return {...speech,current_audio:true,segments:Array.from({length:26},(_,i)=>(
                {start_ms:i*1000,speaker_number:3,text:'Passage '+i,words:[]}))}
        }
        throw Error('Unexpected fetch')
    }
    await draw()
    const reload=query('button[data-glyph="refresh"]')
    check(reload?.title===tr('Refresh') && reload.getAttribute('aria-label')===tr('Refresh') && reload.querySelector('svg'),'Job refresh button')
    check(!reads,'Eager result body')
    const card=query('article')
    const review=card.querySelector('a')
    check(review.hash==='#review='+speech.id && new URL(review.href).searchParams.get('session')===session,'Review link identity')
    check(review.textContent===tr('Review in editor'),'Review link label')
    const heading=card.querySelector('h2')
    check(heading.id===card.getAttribute('aria-labelledby') && review.getAttribute('aria-describedby')===heading.id,'Job label')
    check(heading.textContent.includes(tr('Completed')) && heading.textContent.includes(tr('Speaker audio')),'Track or state')
    check(!heading.textContent.includes('{version}'),'Revision placeholder')
    const full=card.querySelector('details')
    check(full.querySelector('summary').textContent===tr('Full text'),'Result disclosure label')
    const toggle=card.querySelector('.primary')
    full.open=true
    await until(()=>full.textContent.endsWith(body),'full result')
    check(!full.querySelector('b'),'Interpreted result as markup')
    check(toggle.textContent===tr('Review segments'),'Review label')
    await toggle.onclick()
    check(toggle.textContent===tr('Close review') && $(toggle.getAttribute('aria-controls'))===query('section.speech-review'),'Review toggle')
    check(card.scrollWidth<=card.clientWidth+1,'Overflow at phone width')
    const next=Array.from(card.querySelectorAll('button')).find(node=>node.getAttribute('aria-label')===tr('Next'))
    check(next?.title===tr('Next')&&next.querySelector('svg'),'Next page icon')
    await next.onclick()
    const row=card.querySelector('.speech-segment')
    check(row.textContent.endsWith('Passage 15'),'Wrong page')
    check(row.querySelector('strong').textContent===tr('Speaker {number}').replace('{number}',3),'Anonymous group missing')
    const audio=playing=card.querySelector('audio')
    const stamp=row.querySelector('button')
    check(stamp.getAttribute('aria-label')===tr('Play from {time}').replace('{time}','00:00:15'),'Playback label')
    stamp.focus()
    history=[unrelated,speech]
    await refresh()
    check(card.isConnected && row.isConnected && playing===audio && full.open && reads===2,
        'Unrelated job interrupted the review')
    check(document.activeElement===stamp,'Focus changed')
    check(query('article')!==card,'Newer job should be first')
    unrelated.status='running'
    unrelated.check_after_ms=1
    await refresh()
    check(row.isConnected && playing===audio && reads===2,'Progress update interrupted review')
    const pending=query('article')
    unrelated.check_after_ms=2
    await refresh()
    check(pending.isConnected,'Drifting lease countdown rebuilt a card')
    unrelated.queue_state='expired'
    delete unrelated.check_after_ms
    await until(()=>query('article .job-warning'),'expired worker lease')
    check(query('article h2').textContent.includes(tr('Interrupted')) &&
        query('article .job-warning').textContent===tr('The lease expired. Submit a new prompt.'),'Job interruption recovery')
    check(row.isConnected && playing===audio && document.activeElement===stamp,'Deadline interrupted review')
    const submit=query('button.primary')
    check(submit.textContent===tr('Submit a job'),'Missing job control')
    await submit.onclick()
    const [task,track,model,hardware]=$('draft').querySelectorAll('select')
    check(track.selectedOptions[0].text===tr('Speaker audio') && track.value==='speaker','Localised track ID')
    check($('heading').textContent===tr('Send to a registered worker') && task.labels[0].textContent.startsWith(tr('Task')),'Job form')
    const groups=$('draft').querySelector('input[type=checkbox]')
    check(!groups.checked && !groups.disabled,'Diarisation must start off')
    groups.checked=true
    track.onchange()
    check(!groups.checked,'Switched tracks without clearing diarisation')
    groups.checked=true
    task.value='llm'
    task.onchange()
    check(groups.disabled && !groups.checked && model.disabled && track.disabled && hardware.disabled,'Hidden job fields still enabled')
    task.value='rewhisper'
    task.onchange()
    groups.checked=true
    model.value='turbo'
    hardware.value='gpu'
    await $('draft').onsubmit({preventDefault(){}})
    check(submission.diarise===true && submission.kind==='rewhisper' && submission.model==='turbo' && submission.track==='speaker' &&
        submission.upload_id===speech.upload_id && submission.compute==='gpu' && submission.version===3,'Changed wire values')
    check(!$('popup').open && writes===1,'Confirmed submission did not close')
    const previous=submission.operation_id
    check(previous?.length===36,'Missing operation ID')
    interrupted='invalid'
    await submit.onclick()
    const form=$('draft'), type=form.querySelector('select')
    check(!form.querySelector('input[type=checkbox]').checked,'Reused consent on a new job')
    type.value='llm'
    type.onchange()
    const prompt=form.querySelector('textarea')
    prompt.value='What happened at the harbour?'
    await form.onsubmit({preventDefault(){}})
    check(!('diarise' in submission),'LLM job should have no speech options')
    check(writes===2 && $('popup').open && !type.disabled && !prompt.readOnly && form.querySelectorAll('select')[1].disabled,
        'Rejected prompt could not be corrected or changed track visibility')
    interrupted=true
    const sent=form.onsubmit({preventDefault(){}})
    check(type.disabled && prompt.readOnly,'Editable payload while submitting')
    await Promise.all([sent,form.onsubmit({preventDefault(){}})])
    check(writes===3 && $('popup').open && form.lastElementChild.textContent===tr('Check jobs'),'Lost reply allowed duplicate submission')
    check(prompt.value===submission.prompt && prompt.readOnly && type.disabled,'Unconfirmed prompt unavailable to copy')
    check($('problem').textContent===tr('Submission unconfirmed. Check Jobs before submitting again. Copy any prompt you want to keep.'),'Missing submission warning')
    offline=true
    await form.onsubmit({preventDefault(){}})
    check(writes===3 && $('popup').open && prompt.value===submission.prompt &&
        $('problem').textContent===tr('Unable to check jobs. Copy your prompt before closing.'),'Failed check lost the original prompt')
    check(submission.operation_id!==previous && checks===1,'Receipt is not specific to the submitted operation')
    offline=false
    missing=true
    await form.onsubmit({preventDefault(){}})
    check($('popup').open && prompt.readOnly && $('problem').textContent===
        tr('No receipt available yet. Check again before creating another job.'),'Missing receipt lost the prompt')
    missing=false
    wrong=true
    await form.onsubmit({preventDefault(){}})
    check($('popup').open && prompt.readOnly,'Accepted a stale receipt')
    wrong=false
    await form.onsubmit({preventDefault(){}})
    check(writes===3 && checks===4 && !$('popup').open && row.isConnected,'Checking jobs submitted again or interrupted another review')
    check($('notice').textContent===tr('Job received')+' · '+tr('Running'),'Receipt status missing')
    wait=true
    const older=$('view').firstElementChild.refreshJobs()
    const finish=wait
    wait=false
    tracks[0].upload_id=uid()
    await refresh()
    check(!row.isConnected && !playing,'Kept stale audio')
    check(!query('article a'),'Retained review link after upload changed')
    finish([])
    await older
    check(query('article'),'Late response superseded active list')
    refuse=true
    await refresh().catch(()=>{})
    check(!query('article'),'Kept inaccessible results')
    refuse=false
    await refresh()
    check(query('article'),'Failed to restore list')
    published.access.edit=false
    await refresh()
    check(tab!=='Jobs' && !query('.speech-review'),'Kept revoked Jobs tab')
}

const languages=process.argv.includes('--locales')?['en','de','fr','es','ja','ko','zh-CN']:['en']
for(const locale of languages)
    await checkBrowser('Jobs '+locale,probe,{locale,editor:true,options:['--window-size=390,740']})
