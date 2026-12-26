// Exercise long reviews through the release editor with no accounts or devices.
import {randomUUID} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(id,count) {
    Object.defineProperty(navigator,'language',{value:'en'})
    const $=selector=>document.querySelector(selector)
    const check=(ok,message)=>{if (!ok) throw Error(message)}
    const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve))
    const until=async(predicate,step)=>{
        const start=performance.now()
        while (!predicate()) {
            check(performance.now()-start<15000,'Timed out at '+step)
            await frame()
        }
    }
    const report=values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    const elapsed=start=>Math.round((performance.now()-start)*10)/10
    const lines=Array.from({length:count},(_,i)=>({
        id:crypto.randomUUID(),speaker:'Robin',actor:'Captain',tag:'ic',text:'The fairy returns '+i,
        time:'14:22:11',start_ms:i*4000,recording_offset_ms:i*4000,duration_ms:850,source:'Discord'
    }))
    const segments=lines.map((line,i)=>({
        start_ms:line.start_ms,end_ms:line.start_ms+850,text:'The ferry returns '+i,
        words:[{text:'ferry',confidence:i===1 || i===count-1 ? 0.48 : i===0 ? null : 0.65}]
    }))
    const job={id,version:2,track:'speaker',upload_id:id,kind:'rewhisper',status:'completed',has_speech:true}
    const api='/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id
    let detailLoads=0, saves=0, patch
    sessionStorage.setItem('pwq.token','synthetic')
    const fetchAsset=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/')) return fetchAsset(url,options)
        if (url===api) return Response.json({name:'Voyage',version:2,lines})
        if (url===api+'/audio') return Response.json([job])
        if (url===api+'/jobs?speech=true') return Response.json([job])
        if (url===api+'/jobs/'+id) {
            detailLoads++
            return Response.json({...job,current_audio:true,segments})
        }
        if (url===api+'/edit/speech') {
            saves++
            patch=JSON.parse(options.body)
            return Response.json({version:3})
        }
        throw Error('Unexpected API route')
    }
    try {
        await until(()=>$('#track') && !$('#track').hidden,'editor')
        check(!detailLoads,'Unrequested job details')
        let start=performance.now()
        $('#proposals').click()
        await until(()=>$('#speech textarea'),'first change')
        const open=elapsed(start)
        const button=label=>Array.from(document.querySelectorAll('#speech button')).find(e=>e.textContent===label)
        const current=()=>$('#speech textarea').value
        const edit=value=>{
            $('#speech textarea').value=value
            $('#speech textarea').dispatchEvent(new Event('input'))
        }
        const jump=n=>{
            $('#speech nav input').value=String(n)
            $('#speech nav form').requestSubmit()
        }
        const tick=()=>$('#speech article input').click()
        check($('#speech output').value==='1 / '+count,'Wrong suggestion count')
        check($('#speech').scrollWidth<=$('#speech').clientWidth+1,'Review overflow')
        check(document.querySelectorAll('#speech article').length===1,'Unbounded list')
        check($('#speech nav input').getAttribute('aria-label')==='Suggestion number','Missing accessible name')
        for (const n of [0,count+1,2.5]) {
            jump(n)
            check(current()===segments[0].text,'Out of range jump')
        }
        const jumps=[]
        for (let i=0;i<21;i++) {
            const target=Math.floor(i*(count-1)/20)
            start=performance.now()
            jump(target+1)
            check(current()===segments[target].text,'Wrong suggestion')
            await frame()
            jumps.push(elapsed(start))
        }
        jumps.sort((a,b)=>a-b)
        tick()
        edit(' ')
        button('Next uncertain').click()
        check(current()===segments[1].text && $('#speech .primary').disabled,'Missed first uncertain or invalid selection')
        tick()
        check($('#speech .primary').disabled,'Invalid selection lost')
        button('Fix checked suggestion').click()
        check(document.activeElement===$('#speech textarea') && current()===' ','Did not return to invalid edit')
        edit('The last ferry')
        button('Next uncertain').click()
        button('Next uncertain').click()
        check(current()==='The last ferry' && $('#speech article input').checked,'Uncertain navigation lost changes')
        button('Pause review').click()
        await until(()=>!$('#speech'),'pause')
        start=performance.now()
        $('#proposals').click()
        await until(()=>$('#speech textarea'),'resume')
        const resume=elapsed(start)
        check(current()==='The last ferry' && detailLoads===1,'Resume reloaded the job')
        start=performance.now()
        $('#speech .primary').click()
        await until(()=>!$('#speech') && !$('#publish').disabled,'staging')
        const stage=elapsed(start)
        check(!saves,'Unexpected write')
        $('#publish').click()
        await until(()=>$('#dirty').hidden,'save')
        check(saves===1 && patch.changes.length===2 && patch.changes[0].id===lines[1].id &&
            patch.changes[1].id===lines[count-1].id && patch.changes[1].text==='The last ferry','Incorrect saved edits')
        await report({count,open,jumpMedian:jumps[10],jumpMax:jumps[20],resume,stage})
    } catch(error) { await report({error:error.message}) }
}

const count=Number(process.argv[2] ?? 3600), runs=Number(process.argv[3] ?? 3)
if (!Number.isInteger(count) || count<25 || count>12000 || !Number.isInteger(runs) || runs<1 || runs>10)
    throw Error('Expected 25–12000 suggestions and 1–10 runs')
const id=randomUUID()
const query='?workspace='+id+'&campaign='+id+'&session='+id
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('', ['text/html',page])
files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([id,count])+')'])
for (let i=0;i<runs;i++) console.log(JSON.stringify(await browser(files,{path:'/editor/',compact:true,query})))
