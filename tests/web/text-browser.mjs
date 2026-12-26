// In-memory File objects and a generated desktop share. No application server,
// real user files or browser downloads are involved.
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(hosted,feed){
    const $=selector=>document.querySelector(selector)
    const check=(ok,message)=>{ if(!ok)throw Error(message) }
    const until=async(predicate,step)=>{
        const start=performance.now()
        while (!predicate()) {
            check(performance.now()-start<15000,'Timed out at '+step)
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
    }
    const report=values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    Object.defineProperty(navigator,'language',{value:'en'})
    try {
        if(!hosted) {
            await until(()=>$('#open')&&!$('#open').disabled,'standalone editor')
            const files=new DataTransfer()
            files.items.add(new File([feed],'voyage.jsonl'))
            $('#session').files=files.files
            $('#session').dispatchEvent(new Event('change'))
        }
        await until(()=>$('#readable')&&!$('#readable').disabled,'transcript')
        const mode=hosted?'Desktop share':'Local JSONL'
        check($('#mode').textContent===mode && $('#publish').hidden && $('#library').hidden,'Wrong save destination')
        $('#readable').click()
        await until(()=>$('#result-0'),'semantic text')
        check($('#result-0 p').textContent==='First line.','Missing row')
        $('#transcript nav input').value='00:00:04'
        $('#transcript nav form').requestSubmit()
        check(document.activeElement===$('#result-1') && $('#result-1[aria-current]'),'Wrong displayed time')
        $('#result-1 button:last-child').click()
        await until(()=>$('#entry')?.open,'dialog')
        $('#text').value='Second line corrected.'
        $('#edit').requestSubmit()
        check($('#result-1 p').textContent==='Second line corrected.','Missing correction')
        $('#readable').click()
        const {save_copy}=await import('./quill_web.js')
        const copy=save_copy()
        const last=JSON.parse(copy.trim().split('\n').at(-1))
        check(copy.startsWith(feed) && last.type==='correction' && last.ref===2 && last.text==='Second line corrected.',
              'Local history or correction missing')
        check(!$('#dirty').hidden && !$('#transcript article'),'Unsaved edit or hidden row retained')
        await report({textView:'passed',mode})
    } catch(error) { await report({error:error.message}) }
}
const feed=['First line.','Second line.'].map((text,i)=>JSON.stringify({
    seq:i+1,type:'speech',speaker:'Robin',tag:'ic',start_ms:4000*i,text
})+'\n').join('')
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('session.json',['application/json',JSON.stringify({count:2,audio:[],references:false,title:'Voyage'})])
files.set('session.jsonl',['application/x-ndjson',feed])
for (const hosted of [false,true]) {
    files.set('', ['text/html',hosted?page.replace('<html ','<html data-hosted '):page])
    files.set('probe.js',['text/javascript','('+probe.toString()+')(...'+JSON.stringify([hosted,feed])+')'])
    console.log(await browser(files,{rejectEarly:['server.js','speech.js']}))
}
