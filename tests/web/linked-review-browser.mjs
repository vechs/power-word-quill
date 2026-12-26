// Open one particular job, even when newer work is listed first.
import {randomUUID} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(id,stale){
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
    let requested=0,writes=0
    const fetchAsset=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/'))return fetchAsset(url,options)
        if (options.method==='POST')writes++
        if (url===api)return Response.json({name:'Voyage',version:2,lines:[line]})
        if (url===api+'/audio')return Response.json([chosen])
        if (url===api+'/jobs?speech=true')return Response.json(stale?[newer]:[newer,chosen])
        if (url.startsWith(api+'/jobs/'))requested++
        if (url===api+'/jobs/'+id)return Response.json({...chosen,current_audio:true,segments:[
            {start_ms:140,end_ms:960,text:'The ferry',words:[]}
        ]})
        throw Error('Unexpected request')
    }
    try{
        await until(()=>$('#speech[open]'),'linked review')
        check(!location.hash,'Review link not consumed')
        if(stale){
            await until(()=>$('#speech p').textContent.includes('no longer available'),'stale result warning')
            check(!requested && $('#speech select').hidden && !$('#speech textarea'),'Stale choice opened other job')
        }else{
            await until(()=>$('#speech textarea'),'chosen result')
            check($('#speech textarea').value==='The ferry' && $('#speech select').selectedIndex===1 &&
                requested===1,'Not the linked job')
            check(!$('#speech article input').checked && $('#speech .primary').disabled,'Auto-approved result')
        }
        check(!writes && $('#dirty').hidden,'Opening a result must never write')
        await report({linkedReview:'passed',stale})
    }catch(error){await report({error:error.message})}
}
const id=randomUUID()
const query='?workspace='+id+'&campaign='+id+'&session='+id
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('', ['text/html',page])
for(const stale of [false,true]){
    files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([id,stale])+')'])
    console.log(await browser(files,{path:'/editor/',query}))
}
