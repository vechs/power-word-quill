import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(condition,reason)=>{if(!condition)throw Error(reason)}
    check(language==='de' && document.documentElement.lang==='de','German regional locale')
    check($('login').querySelector('h1').textContent==='Deine Kampagnenbibliothek','Sign-in heading')
    check($('login').elements.username.labels[0].textContent===tr('Username'),'Label relationship')
    check($('login').elements.password.type==='password' && !$('login').elements.invitation,'Only username and password inputs')
    check($('login').querySelector('button').value==='login','Login operation')
    check($('filter').getAttribute('aria-label')===tr('Find a session'),'Search accessible name')
    workspace={id:'harbour',user_id:'author',role:'owner'}
    selected={id:'book',campaign_id:'coast'}
    const line={speaker:'Edit',actor:'Sign out',text:'Settings',tag:'ic',notes:[],id:uid()}
    const page=$('view')
    transcript(page,{lines:[line]},'/test')
    check(page.querySelector('p').textContent==='Settings','User text')
    check(page.querySelector('strong').textContent==='Edit · Sign out','Names')
    check(page.querySelector('article button').getAttribute('aria-label')===tr('Edit') && page.querySelector('article button').title===tr('Edit'),'Edit button')
    await page.querySelector('article button').onclick()
    check($('heading').textContent===tr('Edit transcript'),'Translated dialog')
    check($('draft').querySelector('select').value==='ic','Stable tag value')
    $('popup').close()
    tab='Settings'
    const list=el('div')
    document.body.append(list)
    const label='Devices'
    deviceList(list,[{id:uid(),label,kind:'device',expires:'2030-01-01T00:00:00Z'}],generation)
    check(list.querySelector('bdi').textContent===label,'Device label is user data')
    check(list.querySelector('input').placeholder===tr('Find a device by name or #reference'),'Translated search')
    check(list.querySelector('[role=status]').textContent==='Geräte · 1 / 1','Translated device count')
    await list.querySelector('button').onclick()
    check($('heading').textContent===tr('Revoke this login?'),'Translated confirmation')
    check($('popup').scrollWidth<=$('popup').clientWidth,'Device details must wrap on mobile')
}

await checkBrowser('Locale',probe,{locale:'de-AT',options:['--window-size=390,740']})
