// Real browser UI with an in-memory server that loses a successful save reply.
// Never touch the operator's profile, account or recordings.
import {randomUUID} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {browser,bundle,files} from './harness.mjs'

async function probe(id) {
    const $=selector=>document.querySelector(selector)
    const check=(ok,message)=>{if (!ok) throw Error(message)}
    const until=async(predicate,step)=>{
        const start=performance.now()
        while (!predicate()){
            check(performance.now()-start<10000,'Timed out at '+step)
            await new Promise(resolve=>requestAnimationFrame(resolve))
        }
    }
    const report=values=>fetch('results',{method:'POST',body:JSON.stringify(values)})
    Object.defineProperty(navigator,'language',{value:'en'})
    sessionStorage.setItem('pwq.token','synthetic')
    const path='/api/v1/workspaces/'+id+'/sessions/'+id+'/'+id
    const sent=[]
    let reads=0,version=3,connected=false,confirmations=0,replace=false
    const respond=new MutationObserver(()=>{
        const decision=$('.pwq-confirm[open]')
        if (!decision) return
        confirmations++
        decision.querySelector(replace?'button.primary':'button:not(.primary)').click()
    })
    respond.observe(document.documentElement,{childList:true,subtree:true})
    Object.defineProperty(navigator,'onLine',{get:()=>connected})
    const lines=[{id,speaker:'Robin',actor:'Mayor',tag:'ic',text:'Water',time:'12:00:00',start_ms:0}]
    const assets=window.fetch
    window.fetch=(url,options)=>{
        if (!String(url).startsWith('/api/'))return assets(url,options)
        check(options.headers.Authorization==='Bearer synthetic','Wrong identity')
        if(!connected)throw Error('Offline')
        if(url===path+"?version_only=true"){reads++;return Response.json({version})}
        if(url===path)return Response.json({id,campaign_id:id,name:'Voyage',version,lines})
        if(url===path+'/audio')return Response.json([])
        if(url!==path+'/edit')throw Error('Unexpected endpoint')
        const patch=JSON.parse(options.body)
        sent.push(patch)
        if(patch.base!==version)return Response.json({version},{status:409})
        Object.assign(lines[0],patch.changes[0])
        version++
        if(sent.length===1)throw Error('Lost response')
        return Response.json({version})
    }
    async function change(actor) {
        $('#result-0 button:last-child').click()
        await until(()=>$('#entry')?.open,'editor')
        $('#actor').value=actor
        $('#edit').requestSubmit()
        await until(()=>!$('#entry').open,'draft')
    }
    try {
        await until(()=>$('#reload')&&!$('#reload').disabled,'failed initial read')
        check(!$('#offline').hidden && $('#reload').title==='Retry','No reconnect option')
        connected=true
        window.dispatchEvent(new Event('online'))
        check($('#readable').disabled && $('#offline').hidden,'Unexpected reload')
        $('#reload').click()
        await until(()=>$('#readable')&&!$('#readable').disabled,'session')
        $('#readable').click()
        await until(()=>$('#result-0'),'text view')
        lines[0].text='Water at dusk'
        version++
        document.dispatchEvent(new Event('visibilitychange'))
        await until(()=>$('#result-0')?.textContent.includes('Water at dusk'),'automatic update')
        await change('Guide')
        const before=reads
        document.dispatchEvent(new Event('visibilitychange'))
        check(reads===before,'Background poll touched a draft')
        $('#publish').click()
        await until(()=>!$('#publish').disabled,'lost reply')
        check($('#dirty').textContent==='Save unconfirmed' && lines[0].actor==='Guide','Lost reply treated as saved')
        await change('Mayor')
        check(!$('#dirty').hidden && !$('#publish').disabled,'Reverting forgot the pending change')
        const event=new Event('beforeunload',{cancelable:true})
        window.dispatchEvent(event)
        check(event.defaultPrevented,'No draft protection')
        $('#publish').click()
        await until(()=>$('#review').open,'conflict')
        const choice=$('#review select')
        check(choice.required && !choice.value && $('#review').textContent.includes('Guide'),'Conflict already resolved')
        $('#dismiss').click()
        check(!$('#dirty').hidden && sent.length===2,'Cancel discarded edits')
        $('#publish').click()
        await until(()=>$('#review').open,'second conflict')
        check(sent[1].operation_id===sent[2].operation_id,'Retry changed operation')
        $('#review select').value='mine'
        $('#review select').dispatchEvent(new Event('change'))
        $('#review form').requestSubmit()
        check(sent.length===3 && version===5 && !$('#dirty').hidden,'Review unexpectedly published')
        $('#publish').click()
        await until(()=>$('#dirty').hidden,'confirmation')
        check(version===6 && lines[0].actor==='Mayor' && sent[3].base===5,'Final state diverged')
        await change('Navigator')
        connected=false
        window.dispatchEvent(new Event('offline'))
        $('#reload').click()
        await until(()=>!$('#reload').disabled,'failed refresh')
        check(!$('#dirty').hidden && confirmations===0 && !$('#offline').hidden,'Offline draft discarded')
        connected=true
        window.dispatchEvent(new Event('online'))
        check(sent.length===4 && !$('#dirty').hidden && $('#offline').hidden,'Automatic push on reconnect')
        $('#reload').click()
        await until(()=>!$('#reload').disabled,'cancel refresh')
        check(confirmations===1 && $('#speaker-0').textContent.includes('Navigator') && !$('#dirty').hidden,'Cancel lost the draft')
        replace=true
        $('#reload').click()
        await until(()=>!$('#reload').disabled,'confirmed refresh')
        check(confirmations===2 && $('#speaker-0').textContent.includes('Mayor') && $('#dirty').hidden,'Wrong refreshed session')
        await report({recovery:'passed',refresh:'passed'})
    } catch(error) { await report({error:error.message}) }
}

const id=randomUUID()
const page=(await readFile(new URL('index.html',bundle),'utf8'))
    .replace('</head>','<script src="./probe.js"></script></head>')
files.set('', ['text/html',page])
files.set('probe.js',['text/javascript','('+probe.toString()+')('+JSON.stringify(id)+')'])
const query='?workspace='+id+'&campaign='+id+'&session='+id
console.log(await browser(files,{path:'/editor/',query}))
