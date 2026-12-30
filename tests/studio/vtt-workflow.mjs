// Full product surfaces and PostgreSQL. Only the disposable synthetic owner is used.
import {withPreviews,activate,fill} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
process.env.PWQ_PORTAL_DIR='dist/hybrid'
const dest=process.argv[2]
if(dest) await mkdir(dest,{recursive:true})
await withPreviews(async (url,_,password)=>withBrowser(url,async host=>{
    const {evaluate,wait,call,capture}=host
    const has=text=>'document.body.innerText.includes('+JSON.stringify(text)+')'
    const click=label=>activate(host,label)
    async function shots(name){
        for(const [view,width,height] of [['mobile',390,844],['browser',1360,850]]){
            await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
            await delay(200)
            assert.equal(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'),true)
            if(dest)await capture(dest+'/'+view+'-'+name+'.png')
        }
    }
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const f=document.querySelector('#pwq-reader form')
        f.elements.username.value="admin"
        f.elements.password.value=${JSON.stringify(password)}
        f.requestSubmit()
    })()`)
    await click('New Campaign')
    await fill(host,'Campaign name','The Lantern Coast')
    await click('Save')
    await wait(has('New note'))
    await host.visit(url+'campaign-admin')
    await wait(has('Become a GM'))
    assert.equal(await evaluate(has('Campaign wizard')),false)
    await click('Become a GM')
    await wait(has('This change appears'))
    await shots('role')
    await evaluate('[...document.querySelectorAll("[role=dialog] button")].find(b=>b.textContent==="Become a GM").click()')
    await click('Campaign wizard')
    await click('Set game system')
    await click('Encounter')
    await fill(host,'Name','Ambush on Beacon Hill')
    await fill(host,'Creature','Lantern Warden')
    await fill(host,'Description','The beacon flares. The warden blocks the harbour steps.')
    await shots('encounter')
    await click('Check balance')
    await wait(has('40 XP · Trivial'))
    await shots('balance')
    await click('Moderate · 80 XP · Group 1 × 2')
    await click('Save and evaluate')
    await wait(has('80 XP · Moderate'))
    await wait(has('Ambush on Beacon Hill'))
    await shots('drafts')
    console.log('Campaign owner, GM confirmation and encounter save passed')
}))
