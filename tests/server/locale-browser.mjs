import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(condition,reason)=>{if(!condition)throw Error(reason)}
    check(language==='de' && document.documentElement.lang==='de','German regional locale')
    check($('login').querySelector('h1').textContent==='Deine Kampagnenbibliothek','Sign-in heading')
    check($('login').elements.username.labels[0].textContent===tr('Username'),'Label relationship')
    check($('login').elements.password.type==='password' && $('login').elements.invitation,'Preserve inputs')
    check($('login').querySelector('button').value==='login','Login operation')
    check($('filter').getAttribute('aria-label')===tr('Find a session'),'Search accessible name')
    workspace={id:'harbour',user_id:'author',role:'gm'}
    selected={id:'book',campaign_id:'coast'}
    const line={speaker:'Edit',actor:'Sign out',text:'Settings',tag:'ic',notes:[],id:uid()}
    const page=$('view')
    transcript(page,{lines:[line]},'/test')
    check(page.querySelector('p').textContent==='Settings','User text')
    check(page.querySelector('strong').textContent==='Edit · Sign out','Names')
    check(page.querySelector('button').textContent===tr('Edit'),'Edit button')
    await page.querySelector('button').onclick()
    check($('heading').textContent===tr('Edit transcript'),'Translated dialog')
    check($('draft').querySelector('select').value==='ic','Stable tag value')
}

await checkBrowser('Locale',probe,{locale:'de-AT',options:['--window-size=390,740']})
