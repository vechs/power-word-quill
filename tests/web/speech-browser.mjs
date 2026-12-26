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
    const lines = [line,...Array.from({length:25},(_,i)=>({
        ...line,id:crypto.randomUUID(),speaker:'旅行者',actor:'Robin',tag:'unclassified',
        source:'Foundry',foundry:true,recording_offset_ms:null,text:'<b>船</b> · '+i
    }))]
    lines.push({...line,id:crypto.randomUUID(),tag:'rules',speaker:'Guide',source:'Microphone',
        text:'🚢 船旅',words:[{text:'🚢',confidence:null},{text:'船旅',confidence:0.5}]})
    const job={id,version:2,track:'speaker',upload_id:id,kind:'rewhisper',status:'completed',has_speech:true}
    const api='/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id
    const sent=[]
    let examined=false
    const fetchAsset=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/'))return fetchAsset(url,options)
        check(options.headers.Authorization==='Bearer synthetic','Unexpected credential')
        if (url===api)return Response.json({name:'Voyage',version:2,lines})
        if (url===api+'/audio')return Response.json([job])
        if (url===api+'/jobs?speech=true'){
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
        check($('#readable').labels[0].textContent.trim()===labels.text,'Wrong text view label')
        $('#readable').click()
        await until(()=>$('#transcript article'),'text view')
        check($('#transcript').getAttribute('aria-label')===labels.transcript && $('canvas').inert,'Duplicate presentation')
        check(document.querySelectorAll('#transcript article').length===25 && fits($('#transcript')),'Unbounded or overflowing text')
        const attr=(selector,key)=>$(selector).getAttribute(key)
        check(attr('#result-0','aria-labelledby')==='speaker-0' && $('#speaker-0').textContent==='Robin · Mayor','Speaker heading')
        check(attr('#result-0 button','aria-label').includes(labels.play+' · Robin · Mayor · 00:00:04'),'Playback label')
        check(attr('#result-0 button:last-child','aria-label').includes(labels.edit+' · Robin · Mayor'),'Edit label')
        check(!$('#result-1 button') && !$('#result-1 b') && $('#result-1 p').textContent==='<b>船</b> · 0','Unsafe event')
        check($('#transcript nav > button:last-of-type').textContent===labels.next,'Page label')
        $('#transcript nav > button:last-of-type').click()
        check($('#result-25')===document.activeElement && $('#transcript nav > button:last-of-type').disabled,'Page navigation')
        $('#transcript nav button').click()
        check(attr('#transcript nav input','aria-label')===labels.destination,'Untranslated jump field')
        const jump=value=>{
            const field=$('#transcript nav input')
            field.value=value
            field.dispatchEvent(new Event('input'))
            $('#transcript nav form').requestSubmit()
        }
        jump('27')
        check($('#result-26[aria-current]')===document.activeElement,'Wrong direct target')
        $('#readable').click()
        await until(()=>!$('#readable').disabled,'canvas')
        $('#readable').click()
        await until(()=>$('#result-26[aria-current]'),'retained result')
        jump('0:04')
        check($('#result-0[aria-current]')===document.activeElement,'First of equal timestamps')
        const search=value=>{
            $('#find').value=value
            $('#find').dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true,cancelable:true}))
        }
        search('tag:rules')
        check($('#result-26[aria-current] h3').textContent==='Guide · Mayor' && !$('#result-0'),'Filtered keyboard jump')
        jump('2')
        check(!$('#transcript nav input').validity.valid && !$('#result-0'),'Jump outside filter')
        jump('1')
        check($('#result-26')===document.activeElement && !$('#result-0'),'Jump ignored filter')
        $('#confidence').click()
        await until(()=>$('#result-26 p button'),'confidence hint')
        check($('#result-26 p button').textContent==='船旅' && attr('#result-26 p button','aria-label').includes('50%'),'Word label')
        $('#result-26 p button').click()
        await until(()=>$('#entry')?.open,'word editor')
        check($('#text').value==='🚢 船旅' && $('#text').selectionStart===3 && $('#text').selectionEnd===5,'UTF-16 selection')
        $('#cancel').click()
        search('')
        $('#result-0 button:last-child').click()
        await until(()=>$('#entry')?.open,'open correction')
        check($('#text').value==='The fairy','Wrong editing target')
        $('#cancel').click()
        $('#proposals').click()
        await until(()=>$('#speech textarea'),'speech review')
        check($('#speech h2').textContent===labels.review && fits($('#speech')),'Wrong dialog title or overflow')
        check($('#speech textarea').value==='The ferry' && $('#speech .primary').disabled,'Suggestion already selected')
        check($('#speech article small').textContent.includes('44%'),'Missing confidence')
        check($('#speech nav form').hidden && $('#speech nav input').getAttribute('aria-label')===labels.number,'Suggestion jump')
        const button=label=>Array.from(document.querySelectorAll('#speech button')).find(e=>e.textContent===label)
        const proposal=$('#speech textarea')
        proposal.value='The ferry.'
        proposal.dispatchEvent(new Event('input'))
        $('#speech article input').click()
        proposal.value='  '
        proposal.dispatchEvent(new Event('input'))
        check($('#speech .primary').disabled && !button(labels.fix).hidden,'Invalid checked edit')
        button(labels.fix).click()
        check(document.activeElement===$('#speech textarea'),'Fix focus')
        $('#speech textarea').value='The ferry.'
        $('#speech textarea').dispatchEvent(new Event('input'))
        check(!$('#speech .primary').disabled && button(labels.fix).hidden,'Unable to clear bad edit')
        button(labels.pause).click()
        await until(()=>!$('#speech'),'pause review')
        check($('#proposals').textContent===labels.resume && !sent.length && $('#dirty').hidden,'Incorrect pause state')
        const gate=new Event('beforeunload',{cancelable:true})
        window.dispatchEvent(gate)
        check(gate.defaultPrevented,'Paused edits unprotected')
        $('#result-0 button:last-child').click()
        check(!$('#entry').open && $('#status').textContent===labels.finish,'Overlapping draft allowed')
        sessionStorage.removeItem('pwq.token')
        await $('#proposals').onclick()
        check(!$('#speech') && $('#proposals').textContent===labels.resume,'Session changed during pause')
        sessionStorage.setItem('pwq.token','synthetic')
        await $('#proposals').onclick()
        check($('#speech textarea').value==='The ferry.' && $('#speech article input').checked,'Changes lost on resume')
        const leaving=new Event('beforeunload',{cancelable:true})
        window.dispatchEvent(leaving)
        check(leaving.defaultPrevented,'Review is unprotected')
        $('#speech .primary').click()
        await until(()=>!$('#speech'),'stage')
        check(!$('#dirty').hidden && !$('#publish').disabled && !sent.length,'Staging wrote data')
        check($('#result-0 p').textContent==='The ferry.','Draft not visible')
        $('#readable').click()
        check(!$('#readable').checked && $('#transcript').hidden && !$('canvas').inert,'Could not return to GPUI')
        $('#publish').click()
        await until(()=>$('#dirty').hidden,'save')
        check(sent.length===1 && sent[0].job_id===id && sent[0].upload_id===id && sent[0].base===2,'Wrong review identity')
        const [patch]=sent[0].changes
        check(patch.id===id && patch.text==='The ferry.' && Object.keys(patch).length===2,'Incorrect correction')
        $('#readable').click()
        search('tag:rules')
        $('#result-26 button:last-child').focus()
        $('#result-26 button:last-child').click()
        await until(()=>$('#entry')?.open,'filtered edit')
        $('#text').value='🚢 船旅。'
        $('#edit').requestSubmit()
        await until(()=>!$('#entry').open && document.activeElement===$('#result-26'),'restore edited row focus')
        check($('#result-26 p').textContent==='🚢 船旅。' && !$('#dirty').hidden && sent.length===1,'Filtered edit was not staged')
        await report({review:'passed',textView:'passed',language:document.documentElement.lang})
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
    const labels={mode:words['Server editor'],publish:words['Save to server'],review:words['Review speech'],track:words['Speaker audio'],
        destination:words['Go to result number or nearest transcript time'],number:words['Suggestion number'],fix:words['Fix checked suggestion'],
        pause:words['Pause review'],resume:words['Resume review'],finish:words['Finish or cancel the paused review before editing.'],
        text:words['Text view'],transcript:words.Transcript,play:words['Play recording'],edit:words.Edit,next:words['Next page']}
    files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([id,lang,labels])+')'])
    console.log(await browser(files,{path:'/editor/',query,compact:languages.length>1}))
}
