// Exercise the real server UI in an isolated Chrome profile. No PWQ instance,
// password or existing browser session is used.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {mkdtemp,readFile,rm} from 'node:fs/promises'
import {createServer} from 'node:http'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'

async function probe(){
    const check=(condition,reason)=>{if(!condition)throw Error(reason)}
    const wait=async(condition,reason)=>{
        for(let i=0;i<100;i++){
            if(condition())return
            await new Promise(resolve=>setTimeout(resolve,20))
        }
        throw Error(reason)
    }
    const form=$('draft')
    const click=async(label,scope=form)=>{
        const control=Array.from(scope.querySelectorAll('button')).find(b=>b.textContent===label)
        check(control&&!control.disabled,'Missing button '+label)
        await control.onclick()
    }
    workspace={id:'harbour',user_id:'author',role:'gm'}
    selected={id:'book',campaign_id:'coast'}
    const data={...selected,lines:[],references:[]}
    const png=document.createElement('canvas').toDataURL().split(',')[1]
    const id=uid()
    const entry={id:uid(),version:3,author:'author',kind:'note',title:'Map',text:'At dusk\n'+imageMarker(id)+'\nAfterwards',
        visibility:'private',recipients:[],images:[{id,alt:'The pier'}],has_image:true}
    const uploads=[],loads=[],warnings=[]
    let allow=false, rejectGallery=false
    window.confirm=message=>{warnings.push(message);return allow}
    request=async(path,method,body)=>{
        if(method==='PUT'){
            check(path===materialsPath()+'/'+entry.id+(body.images.length?'/illustrated':''),'Wrong image write route')
            if(rejectGallery)throw Error('Unsupported illustrated save')
            uploads.push(body);return
        }
        if(path.endsWith('/materials'))return [entry]
        if(path.includes('/members?'))return [{user_id:'robin',name:'Robin'}]
        if(path.includes('/image')){loads.push(path);return png}
        throw Error('Unexpected request')
    }
    draw=async()=>{}
    const page=$('view')
    block(page,'section-tabs')
    await materials(page,data)
    await wait(()=>page.querySelectorAll('img').length===2,'reader loading')
    check(loads.length===2 && loads.every(path=>path.endsWith('?base=3')),'Image revision')
    check(page.querySelector('.note-prose>figure:nth-child(2) img')?.alt==='The pier','inline placement')
    await materialForm(data,entry)
    const key=(target,key,options={})=>target.dispatchEvent(new KeyboardEvent('keydown',{key,bubbles:true,cancelable:true,...options}))
    const body=form.querySelector('textarea')
    body.focus()
    body.setSelectionRange(3,7)
    key(body,'b',{ctrlKey:true})
    check(body.value.startsWith('At **dusk**'),'bold shortcut')
    key(body,'i',{metaKey:true})
    check(body.value.startsWith('At ***dusk***'),'italic shortcut')
    key(body,'F10',{altKey:true})
    check(document.activeElement.getAttribute('aria-label')==='Heading','toolbar focus')
    key(document.activeElement,'ArrowRight')
    check(document.activeElement.getAttribute('aria-label')==='Bold','toolbar arrow')
    key(document.activeElement,'End')
    check(document.activeElement.textContent==='Preview','toolbar end')
    await click('Preview')
    const preview=form.querySelector('.note-preview')
    check(document.activeElement===preview && preview.querySelector('strong em')?.textContent==='dusk','formatted preview')
    key(preview,'Enter',{metaKey:true})
    check(document.activeElement===body && body.value.slice(body.selectionStart,body.selectionEnd)==='dusk','restore selection')
    key(body,'Enter',{ctrlKey:true})
    $('popup').dispatchEvent(new Event('cancel',{cancelable:true}))
    check(preview.hidden && document.activeElement===body,'Escape returns to editing')
    $('close').click()
    check($('popup').open && warnings.pop()?.includes('Discard'),'cancel unsaved close')
    const gallery=form.querySelector('.illustrations')
    await click('Add illustration')
    const row=gallery.querySelector('.image-list fieldset:last-child')
    const dt=new DataTransfer()
    dt.items.add(new File([Uint8Array.from(atob(png),c=>c.charCodeAt(0))],'example.png',{type:'image/png'}))
    const file=row.querySelector('[type=file]')
    file.files=dt.files
    file.dispatchEvent(new Event('change'))
    row.querySelector('input:not([type])').value='The tide'
    await click('Move up',row)
    await click('Insert at cursor',row)
    await click('Preview')
    await wait(()=>form.querySelectorAll('.note-preview img').length===3,'preview loading')
    await click('Edit')
    const audience=form.querySelector('option[value=selected]').parentElement
    audience.value='selected'
    audience.onchange()
    form.querySelector('input[value=robin]').checked=true
    const submit=()=>form.onsubmit({preventDefault(){}})
    await submit()
    check(!uploads.length && warnings[0]?.includes('Robin') && warnings[0]?.includes('(3)'),'audience warning')
    check($('popup').open,'keep draft when audience change cancelled')
    allow=true
    rejectGallery=true
    await submit()
    check(!uploads.length && $('popup').open && $('problem').textContent.includes('Unsupported'),'keep draft on older server')
    rejectGallery=false
    await submit()
    check(uploads.length===1,'one write')
    const payload=uploads[0]
    check(payload.base===3 && payload.recipients[0]==='robin','revision and audience')
    check(payload.images.length===2 && !payload.images[1].png && payload.images[1].id===id,'reuse existing')
    check(payload.images[0].png && payload.text.includes(imageMarker(payload.images[0].id)),'insert new')
    await wait(()=>!materialEditor,'editor closing')
    await materialForm(data,entry)
    await click('Remove',form.querySelector('.image-list'))
    check(!form.querySelector('textarea').value.includes(imageMarker(id)),'remove marker')
    await submit()
    check(uploads[1].images.length===0,'explicit empty gallery')
    await wait(()=>!materialEditor,'remove editor closing')
    await materialForm(data,entry)
    materialEditor.onRefresh({...entry,version:4})
    await submit()
    check(uploads.length===2 && $('popup').open,'stale revision kept')
    $('popup').close()
    await wait(()=>!materialEditor,'close stale note')
    const proposals=[]
    request=async(path,method,body)=>{
        if(method==='PUT'){proposals.push(body);return}
        if(path.includes('/images/'))return png
        return {proposals:[]}
    }
    await materialReview(materialsPath(),{...entry,author:'other',secrets:[{text:'Forbidden'}]})
    const suggestion=form.querySelector('textarea')
    suggestion.focus()
    suggestion.setSelectionRange(3,7)
    key(suggestion,'i',{ctrlKey:true})
    await click('Preview')
    check(!form.querySelector('.note-preview').textContent.includes('Forbidden'),'no secret preview')
    await click('Edit')
    await click('Send to author')
    check(proposals.length===1 && proposals[0].text.startsWith('At *dusk*') &&
        Object.keys(proposals[0]).sort().join(',')==='action,base,text','proposal sends changed text only')
}

const web=new URL('../../crates/quill_server/web/',import.meta.url)
const assets=new Map()
for(const name of ['index.html','app.js','style.css']){
    const body=await readFile(new URL(name,web),'utf8')
    assets.set('/'+name,body)
}
assets.set('/app.js',assets.get('/app.js')+'\n;('+probe.toString()+`)().then(()=>'',error=>error.message).then(body=>fetch('/result',{method:'POST',body}))`)
const chrome=process.env.PWQ_CHROME||({darwin:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',win32:'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'})[process.platform]||'google-chrome'
const dir=await mkdtemp(join(tmpdir(),'pwq-notebook-'))
const server=createServer()
let browser,timer,origin
try{
    const result=new Promise((resolve,reject)=>{
        timer=setTimeout(()=>reject(Error('Notebook test timed out')),20000)
        server.on('request',(req,res)=>{
            if(req.url==='/result' && req.method==='POST' && req.headers.origin===origin){
                let text=''
                req.on('data',chunk=>{if(text.length<500)text+=chunk})
                req.on('end',()=>{res.writeHead(204).end();if(text)reject(Error(text));else resolve()})
            }else if(assets.has(req.url)){
                const mime={js:'text/javascript',css:'text/css',html:'text/html'}[req.url.split('.').pop()]
                res.setHeader('Content-Type',mime+';charset=utf-8')
                res.end(assets.get(req.url))
            }else res.writeHead(404).end()
        })
    })
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    origin='http://127.0.0.1:'+server.address().port
    browser=spawn(chrome,['--headless','--disable-background-networking','--disable-extensions','--disable-sync',
        '--no-first-run','--no-default-browser-check','--user-data-dir='+dir,origin+'/index.html'],{stdio:'ignore'})
    await Promise.race([result,once(browser,'exit').then(()=>{throw Error('Browser exited')})])
    console.log('Notebook browser checks passed')
}finally{
    clearTimeout(timer)
    server.close()
    server.closeAllConnections()
    if(browser?.pid && browser.exitCode==null && browser.signalCode==null){
        const exit=once(browser,'exit')
        browser.kill()
        await Promise.race([exit,delay(3000,null,{ref:false})])
    }
    await rm(dir,{recursive:true,force:true,maxRetries:3})
}
