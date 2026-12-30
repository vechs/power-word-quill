import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(condition,msg)=>{if(!condition)throw Error(msg)}
    const wait=async(fn,reason)=>{
        for(let i=0;i<100;i++){
            if(fn())return
            await new Promise(resolve=>setTimeout(resolve,20))
        }
        throw Error(reason+' '+$('notice').textContent+' '+$('problem').textContent)
    }
    const click=async(label,scope=$('view'))=>{
        const control=[...scope.querySelectorAll('button')].find(b=>b.getAttribute('aria-label')===label||b.textContent.startsWith(label))
        check(control&&!control.disabled,'Missing '+label)
        await control.onclick()
    }
    const logo=document.querySelector('header img.app-logo')
    await logo.decode()
    check(logo.naturalWidth===512&&logo.naturalHeight===512,'Header logo did not load')
    const stage=sessionStorage.getItem('test.stage')
    function advance(next){sessionStorage.setItem('test.stage',next)}
    const untouched=()=>{
        check(!sessionStorage.getItem('test.violation'),'Network policy violation')
        check(sessionStorage.getItem('pwq.token')==='untouched','Production token changed')
    }
    untouched()
    if(stage==='auto'){
        check(location.hash===''&&$('gate').hidden&&!$('library').hidden,'In-app demo did not sign in')
        check($('view').querySelectorAll('article').length===12,'Missing in-app sample')
        advance('closed')
        $('logout').click()
        document.querySelector('.pwq-confirm button.primary').click()
        return 'pending'
    }
    if(stage==='closed'){
        check(!$('gate').hidden&&$('library').hidden,'Auto-login repeated after sign-out')
        return
    }
    if(stage==='done'){
        check(!$('gate').hidden&&$('library').hidden,'Demo did not sign out')
        advance('auto')
        location.hash='pwq-demo'
        location.reload()
        return 'pending'
    }
    if(!stage){
        const login=$('login')
        const submit=password=>{
            login.elements.username.value='demo'
            login.elements.password.value=password
            login.requestSubmit()
        }
        submit('wrong')
        check($('library').hidden&&!$('notice').hidden,'Accepted wrong credentials')
        submit('demo')
        $('manage').click()
        await click('Licenses',$('account-menu'))
        check($('draft').textContent.includes('CJ Pais'),'Missing bundled demo credit')
        $('close').click()
        untouched()
        check($('view').querySelectorAll('article').length===12,'Missing dialogue or rolls')
        check($('view').querySelectorAll('mark').length===4,'Missing highlights')
        await click('Graph')
        check(document.querySelector('.hub strong').textContent==='The Hollow Beacon','Unexpected graph centre')
        check(document.querySelectorAll('.neighbour').length===8,'Incomplete opening graph')
        await click('Transcript')
        await click('Edit')
        $('draft').querySelector('textarea').value='Changed in this tab'
        $('draft').requestSubmit()
        await wait(()=>$('view').textContent.includes('Changed in this tab'),'Edit failed')
        await click('Notebook')
        check(document.querySelectorAll('.note-index button').length>=13,'Missing entries')
        await click('Discussion',document.querySelector('.note-page'))
        check(document.querySelectorAll('.comments article').length===3,'Missing discussion')
        $('draft').querySelector('textarea').value='Check the log'
        $('draft').requestSubmit()
        await wait(()=>document.querySelectorAll('.comments article').length===4,'Posting failed')
        await document.querySelector('.comments article:last-child .reaction-row button:last-child').onclick()
        const picker=document.querySelector('.emoji-picker[open]')
        picker.querySelector('input').value='🧭'
        await picker.querySelector('.primary').onclick()
        await wait(()=>document.querySelector('.comments article:last-child').textContent.includes('🧭 1'),'Post reaction failed')
        $('popup').close()
        await click('The harbour chart',document.querySelector('.note-index'))
        await wait(()=>document.querySelector('figure img')?.naturalWidth>0,'Missing illustration')
        await click('Board')
        check(document.querySelectorAll('.lane .entry').length===10,'Missing board entries')
        await click('Graph')
        check(document.querySelector('.neighbour'),'No graph connections')
        const before=document.querySelector('.hub').textContent
        await document.querySelector('.neighbour').onclick()
        check(before!==document.querySelector('.hub').textContent,'Graph did not move')
        await click('Timeline')
        check(document.querySelector('.event time').textContent==='2026-10-12','Timeline order')
        await click('Newest first')
        check(document.querySelector('.event time').textContent==='2026-10-22','Timeline reversal')
        await click('Notebook')
        await click('New material')
        const draft=$('draft')
        draft.querySelector('input:not([type])').value='Test material'
        draft.querySelector('textarea').value='Local draft'
        draft.querySelector('[type=date]').value='2026-09-04'
        draft.requestSubmit()
        await wait(()=>document.querySelector('.note-page h1')?.textContent==='Test material','Cannot save note')
        await click('Timeline')
        check(document.querySelector('.event time').textContent==='2026-09-04','Added date not on timeline')
        untouched()
        advance('saved')
        location.reload()
    }else if(stage==='saved'){
        check($('view').textContent.includes('Changed in this tab'),'Lost edit on reload')
        await click('Notebook')
        check($('view').textContent.includes('Test material'),'Lost note on reload')
        await click('New material')
        sessionStorage.setItem('test.now','1799999')
        document.dispatchEvent(new Event('visibilitychange'))
        check($('clock').textContent==='00:01','Early reset')
        advance('expired')
        sessionStorage.setItem('test.now','1800000')
        document.dispatchEvent(new Event('visibilitychange'))
    }else if(stage==='manual'){
        check($('view').textContent.includes('The last ferry slips'),'Manual reset failed')
        untouched()
        advance('done')
        $('logout').click()
        document.querySelector('.pwq-confirm button.primary').click()
    }else{
        check(!$('popup').open&&$('clock').textContent==='30:00','Reset failed')
        check($('view').textContent.includes('The last ferry slips')&&!$('view').textContent.includes('Changed in this tab'),'Stale transcript')
        await click('Notebook')
        check(!$('view').textContent.includes('Test material'),'Stale note')
        await click('Discussion',document.querySelector('.note-page'))
        check(document.querySelectorAll('.comments article').length===3,'Stale discussion')
        $('popup').close()
        untouched()
        advance('manual')
        $('restart').click()
        const confirm=document.querySelector('.pwq-confirm[open]')
        check(confirm && document.activeElement===confirm.querySelector('button'),'Expected safe default focus')
        confirm.querySelector('.primary').click()
    }
    return 'pending'
}

await checkBrowser('Demo',probe,{demoOrigin:process.argv[2]})
