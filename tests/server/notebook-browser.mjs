import {checkBrowser} from './browser.mjs'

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
    workspace={id:'harbour',user_id:'author',role:'owner'}
    selected={id:'book',campaign_id:'coast'}
    const data={...selected,lines:[],references:[]}
    const png=document.createElement('canvas').toDataURL().split(',')[1]
    const id=uid()
    const entry={id:uid(),version:3,author:'author',kind:'note',title:'Map',text:'At dusk\n'+imageMarker(id)+'\nAfterwards',
        visibility:'private',recipients:[],images:[{id,alt:'The pier'}],has_image:true}
    const uploads=[],loads=[],warnings=[]
    let allow=false, rejectGallery=false
    answerDialogs(message=>{warnings.push(message);return allow})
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
    await $('close').onclick()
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
    Object.assign(entry,{kind:'knowledge',images:[],text:'A harbour',tags:['port'],category:'Location',status:'theory'})
    await materialForm(data,entry)
    check(form.querySelector('.illustrations').closest('[hidden]') &&
        form.querySelector('.secret-fields').closest('[hidden]'),'Knowledge hides private-only controls')
    check(!form.querySelector('.note-fields input[type=file]').closest('[hidden]'),'Knowledge cover visible')
    await submit()
    await wait(()=>!materialEditor,'knowledge editor closing')
    check(uploads[2].tags[0]==='port' && uploads[2].reviewed_cover && !uploads[2].secrets,'safe Knowledge fields')
    Object.assign(entry,{kind:'note',images:[{id,alt:'The pier'}],text:'At dusk\n'+imageMarker(id)+'\nAfterwards'})

    const proposals=[], leases=[]
    request=async(path,method,body)=>{
        if(path.endsWith('/presence')){
            leases.push(body)
            return {others:1}
        }
        if(method==='PUT'){proposals.push(body);return}
        if(path.includes('/images/'))return png
        return {proposals:[]}
    }
    await materialReview(materialsPath(),{...entry,visibility:'campaign',author:'other',secrets:[{text:'Forbidden'}]})
    check(!leases.length,'Opening the review shared presence')
    await click('Review together',$('popup'))
    check(leases.length===1 && leases[0].active && leases[0].base===3 &&
        Object.keys(leases[0]).sort().join(',')==='active,base,lease','Unexpected presence fields')
    check($('popup').textContent.includes('One other person is reviewing.'),'Presence count')
    await click('Leave review count',$('popup'))
    check(!leases[1].active && leases[1].lease===leases[0].lease,'Incorrect presence leave')
    await click('Review together',$('popup'))
    const suggestion=form.querySelector('textarea')
    suggestion.focus()
    suggestion.setSelectionRange(3,7)
    key(suggestion,'i',{ctrlKey:true})
    await click('Preview')
    check(!form.querySelector('.note-preview').textContent.includes('Forbidden'),'no secret preview')
    await click('Edit')
    await click('Send to author')
    await wait(()=>leases.length===4 && !leases[3].active,'Closing did not end presence')
    check(proposals.length===1 && proposals[0].text.startsWith('At *dusk*') &&
        Object.keys(proposals[0]).sort().join(',')==='action,base,text','proposal sends changed text only')
    await wait(()=>!materialEditor,'submission did not close')
    const edits=[{id:uid(),name:'Rowan'},{id:uid(),name:'Sam'}]
    const pair=edits.map(edit=>edit.id)
    let supported=false
    request=async(path,method,body)=>{
        if(method==='PUT'){ proposals.push(body); return }
        if(path.includes('alongside=')){
            check(path.endsWith('proposal='+pair[0]+'&alongside='+pair[1]),'Unexpected pair order')
            return {pair:supported?pair:null,text:'At dawn\nSet sail'}
        }
        return {proposals:edits,history:[]}
    }
    await materialReview(materialsPath(),entry)
    for(const box of form.querySelectorAll('input[type=checkbox]'))box.click()
    await click('Compare together')
    check($('problem').textContent.includes('unavailable'),'Older server must not show unverified joint changes')
    supported=true
    await click('Compare together')
    check(form.querySelector('del') && form.querySelector('ins'),'Review should mark both sides of the revision')
    allow=false
    await click('Publish together')
    check(proposals.length===1,'Cancelled joint review published')
    allow=true
    await click('Publish together')
    check(proposals.length===2 && proposals[1].action==='combine' && proposals[1].base===3 &&
        proposals[1].pair.join()===pair.join() && !proposals[1].text,'Joint publication is pinned to two exact proposal IDs')

    await wait(()=>!materialEditor,'Review did not close')
    const secret={id:uid(),text:'The bell is missing',revealed:false}
    const note={...entry,images:[],text:'Harbour',has_image:false,secrets:[secret]}
    let writes=0
    request=async(path,method,body)=>{
        if(path===materialsPath())return [note]
        if(method==='PUT' && path===materialsPath()+'/'+note.id+'/secrets/'+secret.id){
            check(body.base===note.version && body.revealed!==secret.revealed,'Stale secret request')
            secret.revealed=body.revealed
            note.version++
            writes++
            return
        }
        throw Error('Unexpected secret request')
    }
    async function renderEye(){
        page.replaceChildren()
        block(page,'section-tabs')
        await materials(page,data)
        return page.querySelector('.note-secret button')
    }
    allow=false
    const closed=await renderEye()
    check(closed.title==='Reveal' && closed.getAttribute('aria-label').includes('Reveal') &&
        closed.querySelector('svg').getAttribute('aria-hidden')==='true' && !closed.querySelector('circle'),'Closed eye')
    await closed.onclick()
    check(writes===0,'Cancelled reveal')
    allow=true
    await closed.onclick()
    const opened=await renderEye()
    check(writes===1 && opened.title==='Hide' && opened.querySelector('circle'),'Open eye')
    await opened.onclick()
    check(writes===2 && !secret.revealed,'Confirmed re-hide')
    workspace.role='player'
    secret.revealed=true
    check(!await renderEye(),'Reader cannot change visibility')
}

await checkBrowser('Notebook',probe)
