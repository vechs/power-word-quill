// Headless end-to-end review with the built WebAssembly renderer, a disposable
// profile, and local, synthetic HTTP responses. No real account or input devices.
import {randomUUID} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(id,lang,labels) {
    Object.defineProperty(navigator,'language',{value:lang})
    const $=selector=>document.querySelector(selector)
    const check=(ok,message)=>{if (!ok)throw Error(message)}
    const until=async(predicate,step)=>{
        const start=performance.now()
        while (!predicate()) {
            check(performance.now()-start<15000,'Timed out at '+step)
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
    }
    const report=values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    sessionStorage.setItem('pwq.token','synthetic')
    const line={id,speaker:'Robin',actor:'Mayor',tag:'ic',text:'The fairy',time:'14:22:11',
        start_ms:4000,recording_offset_ms:150,duration_ms:850,source:'Discord'}
    const job={id,version:2,track:'speaker',upload_id:id,kind:'rewhisper',status:'completed',has_speech:true}
    const api='/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id
    const sent=[]
    let examined=false
    const fetchAsset=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/'))return fetchAsset(url,options)
        check(options.headers.Authorization==='Bearer synthetic','Unexpected credential')
        if (url===api)return Response.json({name:'Voyage',version:2,lines:[line]})
        if (url===api+'/audio')return Response.json([job])
        if (url===api+'/jobs'){
            examined=true
            return Response.json([job])
        }
        if (url===api+'/jobs/'+id)return Response.json({...job,current_audio:true,segments:[
            {start_ms:140,end_ms:960,text:'The ferry',words:[{text:'The',confidence:null},{text:'ferry',confidence:0.44}]}
        ]})
        if (url===api+'/edit/speech'){
            sent.push(JSON.parse(options.body))
            return Response.json({version:3})
        }
        throw Error('Unexpected API route')
    }
    try {
        await until(()=>$('#publish')&&!$('#publish').hidden,'open server editor')
        check(document.documentElement.lang===lang && $('#mode').textContent===labels.mode,'Wrong mode or language')
        check($('#publish').textContent===labels.publish && $('#proposals').textContent===labels.review,'Untranslated toolbar')
        await until(()=>!$('#track').hidden,'track picker')
        check($('#track').options[1].text===labels.track,'Untranslated track name')
        const fits=node=>node.scrollWidth<=node.clientWidth+1
        check(fits($('header')) && fits($('section')),'Toolbar overflow')
        check(!examined && $('#publish').disabled && $('#dirty').hidden,'Unrequested data or dirty draft')
        $('#proposals').click()
        await until(()=>$('#speech textarea'),'speech review')
        check($('#speech h2').textContent===labels.review && fits($('#speech')),'Wrong dialog title or overflow')
        check($('#speech textarea').value==='The ferry' && $('#speech .primary').disabled,'Suggestion already selected')
        check($('#speech article small').textContent.includes('44%'),'Missing confidence')
        const proposal=$('#speech textarea')
        proposal.value='The ferry.'
        proposal.dispatchEvent(new Event('input'))
        $('#speech input').click()
        const leaving=new Event('beforeunload',{cancelable:true})
        window.dispatchEvent(leaving)
        check(leaving.defaultPrevented,'Review is unprotected')
        $('#speech .primary').click()
        await until(()=>!$('#speech'),'stage')
        check(!$('#dirty').hidden && !$('#publish').disabled && !sent.length,'Staging wrote data')
        $('#publish').click()
        await until(()=>$('#dirty').hidden,'save')
        check(sent.length===1 && sent[0].job_id===id && sent[0].upload_id===id && sent[0].base===2,'Wrong review identity')
        const [patch]=sent[0].changes
        check(patch.id===id && patch.text==='The ferry.' && Object.keys(patch).length===2,'Incorrect correction')
        await report({review:'passed',language:document.documentElement.lang})
    } catch(error) { await report({error:error.message}) }
}
const id=randomUUID()
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('', ['text/html',page])
const query='?workspace='+id+'&campaign='+id+'&session='+id
const languages=process.argv.includes('--locales')?['en','de','fr','es','ja','ko','zh-CN']:['en']
for(const lang of languages) {
    const words=JSON.parse(files.get('locales/'+lang+'.json')[1])
    const labels={mode:words['Server editor'],publish:words['Save to server'],review:words['Review speech'],track:words['Speaker audio']}
    files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([id,lang,labels])+')'])
    console.log(await browser(files,{path:'/editor/',query,compact:languages.length>1}))
}
