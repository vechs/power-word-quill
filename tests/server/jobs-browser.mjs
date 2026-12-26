// Exercise real Jobs DOM updates and deliberately reorder synthetic replies.
import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(ok,reason)=>{if(!ok)throw Error(reason)}
    const query=selector=>$('view').querySelector(selector)
    const until=async(predicate,step)=>{
        for(let i=0;i<120;i++){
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
        upload_id:uid(),has_speech:true}
    const unrelated={id:uid(),kind:'llm',version:3,status:'queued'}
    const tracks=[{track:'speaker',upload_id:speech.upload_id}]
    const body='<b>Untrusted text</b>'
    const path=sessionPath()
    let history=[speech],refuse=false,wait,reads=0
    request=async(url,method='GET')=>{
        check(method==='GET','Unexpected write')
        if(url===root()+'/catalog?view=true')return {sessions:[structuredClone(published)]}
        if(url===path+'?view=true' && tab==='Transcript')return {lines:[]}
        if(url===path+'/audio')return structuredClone(tracks)
        if(url===path+'/jobs?summary=true'){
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
                {start_ms:i*1000,text:'Passage '+i,words:[]}))}
        }
        throw Error('Unexpected fetch')
    }
    await draw()
    check(!reads,'Eager result body')
    const card=query('article')
    const review=card.querySelector('a')
    check(review.hash==='#review='+speech.id && new URL(review.href).searchParams.get('session')===session,'Review link identity')
    check(review.textContent===tr('Review in editor'),'Review link label')
    const full=card.querySelector('details')
    const toggle=card.querySelector('.primary')
    full.open=true
    await until(()=>full.textContent.endsWith(body),'full result')
    check(!full.querySelector('b'),'Interpreted result as markup')
    await toggle.onclick()
    const next=Array.from(card.querySelectorAll('button')).find(node=>node.textContent===tr('Next'))
    await next.onclick()
    const row=card.querySelector('.speech-segment')
    check(row.textContent.endsWith('Passage 15'),'Wrong page')
    const audio=playing=card.querySelector('audio')
    const stamp=row.querySelector('button')
    stamp.focus()
    history=[unrelated,speech]
    await refresh()
    check(card.isConnected && row.isConnected && playing===audio && full.open && reads===2,
        'Unrelated job interrupted the review')
    check(document.activeElement===stamp,'Focus changed')
    check(query('article')!==card,'Newer job should be first')
    unrelated.status='running'
    await refresh()
    check(row.isConnected && playing===audio && reads===2,'Progress update interrupted review')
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

await checkBrowser('Jobs',probe,{editor:true,options:['--window-size=390,740']})
