// Exercise the hybrid Session access form without modifying anyone's grants.
// The account, database, campaign, member list and recordings are disposable.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withPreviews,activate,fill} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const dir='dist/review'
await mkdir(dir,{recursive:true})
const fixture={
    members:[
        {user_id:'river',role:'viewer',name:'River',role_source:'workspace'},
        {user_id:'tide',role:'owner',name:'Tide',role_source:'campaign'}
    ],
    sessions:['The Silent Beacon','The Lantern Guild','A Storm at Dusk','Fog and Fire','The Keeper',
        'A Bell in the Mist','Finch Returns'].map((name,i)=>({id:'voyage'+i,name,tracks:['Robin','Sam']})),
    writing:{total:12,campaign:4,gm:3,selected:{river:2}}
}
await withPreviews(async(url,_,password)=>withBrowser(url,async host=>{
    const {evaluate,wait,call,capture}=host
    const click=label=>activate(host,label)
    const has=phrase=>'document.querySelector("[role=dialog]")?.innerText.includes('+JSON.stringify(phrase)+')'
    const select=(i,value)=>evaluate(`(()=>{
        const control=document.querySelectorAll('[role=dialog] select')[${i}]
        control.value=${JSON.stringify(value)}
        control.dispatchEvent(new Event('change',{bubbles:true}))
    })()`)
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const form=document.querySelector('#pwq-reader form')
        form.elements.username.value='admin'
        form.elements.password.value=${JSON.stringify(password)}
        form.requestSubmit()
    })()`)
    await click('New Campaign')
    await fill(host,'Campaign name','The Lantern Coast')
    await click('Save')
    await wait('document.body.innerText.includes("New note")')
    const checkSection=async (label, expected, view)=>{
        await click(label)
        await wait('document.querySelector(".admin-detail")?.innerText.includes('+JSON.stringify(expected)+')')
        for(const [width,height] of [[390,844],[1360,850]]){
            await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
            await wait('innerWidth==='+width)
            await evaluate('document.fonts.ready.then(()=>true)')
            await delay(180)
            assert.deepEqual(await evaluate(`[...document.querySelectorAll('.admin-sections [aria-pressed=true]')].map(b=>b.textContent.trim())`),[label])
            assert(await evaluate(`document.documentElement.scrollWidth<=innerWidth+1 && [...document.querySelectorAll('.admin-sections button')].every(b=>
                b.hasAttribute('data-glyph') && b.scrollWidth<=b.clientWidth+1 && b.scrollHeight<=b.clientHeight+1 && (innerWidth>500 || b.offsetHeight>=44))`))
            await capture(dir+'/'+view+'-'+width+'.png')
        }
    }
    await host.visit(url+'workspace-admin')
    await wait('document.body.innerText.includes("Recording limit")')
    await checkSection('Members','Pending invitations','workspace-members')
    await checkSection('Workers','Register worker','workspace-workers')
    await host.visit(url+'campaign-admin')
    await wait('document.body.innerText.includes("Session access")')
    await checkSection('Membership','Transfer or delete campaign','campaign-membership')
    await checkSection('General','Session access','campaign-settings')
    await evaluate(`(()=>{
        const fetch=window.fetch
        window.accessRequests=[]
        window.fetch=(url,...args)=>{
            const path=new URL(url,location.origin).pathname
            if(path.includes('/campaigns/') && path.includes('/access')){
                window.accessRequests.push(args[0]?.method||'GET')
                return Promise.resolve(Response.json(${JSON.stringify(fixture)}))
            }
            return fetch.call(window,url,...args)
        }
    })()`)
    await click('Session access')
    await wait(has('6 of 12 visible'))
    await click('Next')
    await wait(has('Finch Returns · Transcript and audio'))
    await select(1,'hidden')
    await wait(has('No sessions match this view.'))
    await select(0,'tide')
    await wait(has('7 of 12 visible'))
    await wait(has('The Silent Beacon · Transcript and audio'))
    assert.equal(await evaluate(has('Finch Returns · Transcript and audio')),false)
    for(const [width,height] of [[390,844],[1360,850]]){
        await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
        await wait('innerWidth==='+width)
        await evaluate('document.fonts.ready.then(()=>true)')
        await delay(200)
        assert.ok(await evaluate(`(()=>{
            const panel=document.querySelector('[role=dialog]')
            const preview=[...panel.querySelectorAll('strong')].find(el=>el.textContent.startsWith('Preview as'))
            preview.scrollIntoView({block:'start'})
            return panel.scrollWidth<=panel.clientWidth+1 && document.documentElement.scrollWidth<=innerWidth+1
        })()`))
        await delay(250)
        await capture(dir+'/access-preview-'+width+'.png')
    }
    assert.deepEqual(await evaluate('window.accessRequests'),['GET'])
    console.log('Session access audience, pagination, filter reset and read-only preview passed.')
}))
