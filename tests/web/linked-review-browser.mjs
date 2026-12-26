// Open one particular job, even when newer work is listed first.
import {randomUUID} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(id,stale,interrupted){
    Object.defineProperty(navigator,'language',{value:'en'})
    const $=selector=>document.querySelector(selector)
    const check=(ok,message)=>{if(!ok)throw Error(message)}
    const until=async(predicate,step)=>{
        const start=performance.now()
        while (!predicate()) {
            check(performance.now()-start<15000,'Timed out at '+step)
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
    }
    const report=values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    sessionStorage.setItem('pwq.token','synthetic')
    location.hash='review='+id
    const line={id,speaker:'Robin',actor:'Mayor',tag:'ic',text:'The fairy',time:'14:22:11',
        start_ms:4000,recording_offset_ms:150,duration_ms:850,source:'Discord'}
    const chosen={id,version:2,track:'speaker',upload_id:id,kind:'rewhisper',status:'completed',has_speech:true}
    const newer={...chosen,id:crypto.randomUUID()}
    const api='/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id
    let requested=0,writes=0,lists=0,audio=0,delayed
    const fetchAsset=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/'))return fetchAsset(url,options)
        if (options.method==='POST')writes++
        if (url===api)return Response.json({name:'Voyage',version:2,lines:[line]})
        if (url===api+'/audio'){
            audio++
            return Response.json([chosen])
        }
        if (url===api+'/jobs?speech=true'){
            lists++
            if(interrupted && lists===1)return new Response(null,{status:503})
            return Response.json(stale?[newer]:[newer,chosen])
        }
        if (url.startsWith(api+'/jobs/')) {
            requested++
            if(interrupted && requested===1)throw Error('Offline')
        }
        if (url===api+'/jobs/'+id)return Response.json({...chosen,current_audio:true,segments:[
            {start_ms:140,end_ms:960,text:'The ferry',words:[]}
        ]})
        if (url===api+'/jobs/'+newer.id){
            const result=Response.json({...newer,current_audio:true,segments:[
                {start_ms:145,end_ms:965,text:'The <b>fairy</b>',words:[]}
            ]})
            if(!delayed)return new Promise(resolve=>delayed=()=>resolve(result))
            return result
        }
        throw Error('Unexpected request')
    }
    try{
        await until(()=>$('#speech[open]'),'linked review')
        check(!location.hash,'Review link not consumed')
        if(interrupted){
            const retry=()=>Array.from(document.querySelectorAll('#speech button')).find(e=>e.textContent==='Retry' && !e.hidden)
            await until(retry,'retry failed list')
            check(!requested,'Loaded job before list arrived')
            retry().click()
            await until(retry,'retry failed detail')
            check(requested===1,'Wrong retry count')
            retry().click()
        }
        if(stale){
            await until(()=>$('#speech p').textContent.includes('no longer available'),'stale result warning')
            check(!requested && $('#speech select').hidden && !$('#speech textarea'),'Stale choice opened other job')
        }else{
            await until(()=>$('#speech textarea'),'chosen result')
            check($('#speech textarea').value==='The ferry' && $('#speech select').selectedIndex===1 &&
                requested===(interrupted?2:1),'Not the linked job')
            check(!$('#speech article input').checked && $('#speech .primary').disabled,'Auto-approved result')
        }
        if(!stale){
            const other=$('#speech select:nth-of-type(2)')
            const edit=$('#speech textarea')
            edit.value='Private text'
            edit.dispatchEvent(new Event('input'))
            check(other.options.length===2 && !other.hidden,'Missing comparison')
            other.selectedIndex=1
            const first=other.onchange()
            await until(()=>delayed,'first comparison')
            other.selectedIndex=0
            await other.onchange()
            delayed()
            await first
            check($('#speech aside').hidden && !$('#speech aside p'),'Late run returned after clearing')
            other.selectedIndex=1
            await other.onchange()
            check($('#speech aside p').textContent==='The <b>fairy</b>' && !$('#speech aside b'),'Wrong or unsafe comparison')
            check($('#speech textarea')===edit && edit.value==='Private text' && !$('#speech article input').checked,
                'Comparison changed the draft')
        }
        check(!writes && $('#dirty').hidden,'Opening a result must never write')
        check(audio===1 && lists===(interrupted?2:1),'Redundant catalogue or job history request')
        await report({linkedReview:'passed',stale,interrupted})
    }catch(error){await report({error:error.message})}
}
const id=randomUUID()
const query='?workspace='+id+'&campaign='+id+'&session='+id
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('', ['text/html',page])
for(const [stale,interrupted] of [[false,false],[true,false],[false,true]]){
    files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([id,stale,interrupted])+')'])
    console.log(await browser(files,{path:'/editor/',query}))
}
