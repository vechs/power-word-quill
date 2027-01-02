// Exercise real hybrid controls with a synthetic capabilities response.
// Never open a payment session. Verify checkout transport in billing-host.mjs.
import assert from 'node:assert/strict'
import {mkdir,readFile} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,withPreviews} from './portal-host.mjs'
process.env.PWQ_PORTAL_DIR='dist/hybrid'
const dashboard=JSON.parse(await readFile(new URL('./fixtures/plan-page.json',import.meta.url),'utf8'))
const data={
    plugins:[{id:'fixture',name:'Test provider',version:'1.1.0',pages:[dashboard]}],
    version:1, deployment:'managed', tier:'Voyager',
    storage:{limit_bytes:10000000000,used_bytes:9876543210},
    campaigns:{limit:null,owned:11},
    intelligence:{monthly_bytes:0,used_bytes:0,monthly_usd_micros:0,used_usd_micros:0},
    capabilities:{billing:true},
    billing:{portal:true,priority:1,status:'grace',grace_until:'2027-04-08T00:00:00Z',plans:[
        {tier:'Explorer-Monthly',plan_tier:'Explorer',interval:'month',currency:'USD',currency_exponent:2,amount_minor:999,priority:2,storage_gb:29,campaigns:45,monthly_bytes:1500000,monthly_usd_micros:3500000,relay:true,wizard:true,checkout:true},
        {tier:'Explorer-Annual',plan_tier:'Explorer',interval:'year',currency:'USD',currency_exponent:2,amount_minor:9990,priority:2,storage_gb:29,campaigns:45,monthly_bytes:1500000,monthly_usd_micros:3500000,relay:true,wizard:true,checkout:true},
        {tier:'Developer',plan_tier:'Navigator',sandbox:true,interval:'month',currency:'USD',currency_exponent:2,amount_minor:0,priority:3,storage_gb:83,campaigns:null,monthly_bytes:4500000,monthly_usd_micros:6500000,relay:true,wizard:true,api:true,mcp:true,checkout:true}
    ]}
}
await withPreviews(async(url,_,pass)=>{
    for(const browser of [withBrowser,...(process.argv.includes('--firefox')?[withFirefox]:[])]){
        await browser(url,async host=>{
            const {evaluate,wait,capture,call}=host
            await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
            await evaluate(`(()=>{
                const fetch=window.fetch
                window.fixturePlan=${JSON.stringify(data)}
                window.planReads=0
                window.fetch=(url,...args)=>{
                    const path=new URL(url,location.origin).pathname
                    if(path==='/api/v1/capabilities'){
                        window.planReads++
                        return Promise.resolve(Response.json(window.fixturePlan))
                    }
                    if(path.includes('/cloud/'))throw Error('Unexpected checkout')
                    return fetch.call(window,url,...args)
                }
                const form=document.querySelector('#pwq-reader form')
                form.elements.username.value='admin'
                form.elements.password.value=${JSON.stringify(pass)}
                form.requestSubmit()
            })()`)
            await wait('location.pathname==="/campaigns" && document.querySelector("[data-avatar]")')
            await evaluate('document.querySelector("[data-avatar]").click()')
            await activate(host,'Plan and usage')
            await wait('document.querySelector(".plan-metrics progress") && document.querySelectorAll(".plan-offer").length===2')
            assert.equal(await evaluate(`(()=>{
                const button=document.querySelector('.plan-panel button.refresh-action[data-glyph]')
                return button?.title==='Refresh' && button.getAttribute('aria-label')==='Refresh' &&
                    getComputedStyle(button,'::before').display!=='none'
            })()`),true)
            assert.equal(await evaluate('document.querySelector(".quota-warning").textContent'),'Nearing limit')
            assert.equal(await evaluate('document.querySelector(".plan-offer button").disabled'),false)
            assert.equal(await evaluate('document.querySelector(".plan-panel").innerText.includes("Unlimited")'),true)
            assert.equal(await evaluate('location.pathname'),'/preferences')
            assert.equal(await evaluate('document.querySelector(".plan-price").textContent'),'USD 9.99 / month')
            assert.equal(await evaluate('document.querySelector(".plan-sandbox").textContent.includes("Sandbox")'),true)
            await activate(host,'Compare plans')
            await wait('document.activeElement?.textContent==="Other plans"')
            await activate(host,'Annual')
            await wait('document.querySelector(".plan-price")?.textContent==="USD 99.90 / year"')
            assert.equal(await evaluate('document.querySelectorAll(".plan-offer").length'),1)
            assert.equal(await evaluate('document.querySelector(".plan-period[aria-pressed=true]").textContent'),'Annual')
            await activate(host,'Monthly')
            await wait('document.querySelectorAll(".plan-offer").length===2')
            if(browser===withBrowser){
                for(const width of [1440,390]){
                    await call('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false})
                    await wait('window.innerWidth==='+width+' && document.querySelector(".plan-panel")')
                    await evaluate('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
                    assert.ok(await evaluate('document.querySelector(".plan-panel").scrollWidth<=document.querySelector(".plan-panel").clientWidth'))
                    await evaluate('document.querySelector("[data-preferences]").scrollIntoView({block:"start"})')
                    assert(await evaluate(`(()=>{
                        const tabs=[...document.querySelectorAll('[data-pref-tabs] [role=tab]')]
                        return tabs.length===5 && tabs.every(tab=>tab.offsetTop===tabs[0].offsetTop && tab.scrollWidth<=tab.clientWidth)
                    })()`),'All five preference tabs fit at the reference widths')
                    if(width===1440)assert(await evaluate(`[...document.querySelectorAll(".plan-offer button")].every(button=>button.getBoundingClientRect().bottom<=innerHeight)`),
                        'Both offer actions should fit in the first screen of the wide synthetic plan')
                    const shot=process.argv.includes('--capture')
                    if(shot){
                        await mkdir('dist/review',{recursive:true})
                        await capture('dist/review/plan-'+width+'.png')
                    }
                    const compare='[...document.querySelectorAll(".plan-panel button")].find(el=>el.textContent==="Compare plans")'
                    const [x,y,visible]=await evaluate(`(()=>{
                        const button=${compare}
                        const r=button.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2
                        return [x,y,r.bottom<innerHeight/2 && document.elementFromPoint(x,y)===button]
                    })()`)
                    assert(visible,'Compare plans must be visible below the sticky header')
                    await host.click(x,y)
                    await wait('document.activeElement?.textContent==="Other plans"')
                    assert(await evaluate(`(()=>{
                        const heading=document.activeElement.getBoundingClientRect()
                        return heading.top>=0 && document.querySelector('.plan-price').getBoundingClientRect().bottom<innerHeight
                    })()`),'Comparing should expose prices without opening checkout')
                    if(shot)await capture('dist/review/offers-'+width+'.png')
                }
            }
            // No manual refresh or navigation. A missed socket event must not
            // leave the previous tier on screen after returning from checkout.
            await evaluate("window.fixturePlan.tier='Reconciled'")
            await wait('document.querySelector(".plan-panel")?.innerText.includes("Reconciled")')
            assert.equal(await evaluate('document.querySelector(".plan-period[aria-pressed=true]").textContent'),'Monthly')
            await activate(host,'General')
            await wait('!document.querySelector(".plan-panel")')
            await activate(host,'Plan')
            await wait('document.querySelector(".plan-offer button")')
            // The same authorised offer actions must work in a plugin workspace or
            // a dialog. Each one returns to the original host route, without checkout.
            for(const mode of ['workspace','modal']){
                await evaluate(`Object.assign(window.fixturePlan.plugins[0].pages[0],{
                    presentation:'${mode}',title:'Review allowances'
                })&&document.querySelector(".plan-panel .refresh-action").click()`)
                await wait('document.querySelector(".plan-panel h3")?.innerText==="Review allowances"')
                await activate(host,'Done')
                await wait('location.pathname==="/campaigns"')
                await evaluate('document.querySelector("[data-avatar]").click()')
                await activate(host,'Review allowances')
                const section=mode==='modal'?'[role=dialog]':'main'
                await wait('document.querySelector('+JSON.stringify(section+' .plan-offer')+')')
                assert.equal(await evaluate('location.pathname'),'/campaigns')
                if(process.argv.includes('--capture')){
                    for(const width of call?[1440,390]:[null]){
                        if(call)await call('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false})
                        await wait('document.querySelector(".plan-panel").scrollWidth<=document.querySelector(".plan-panel").clientWidth')
                        await capture('dist/review/plan-'+mode+'-'+(width||'firefox')+'.png')
                    }
                }
                await activate(host,'Compare plans')
                await wait('document.activeElement?.textContent==="Other plans"')
                await activate(host,'Annual')
                await wait('document.querySelector(".plan-price")?.textContent==="USD 99.90 / year"')
                await activate(host,'Monthly')
                await wait('document.querySelectorAll(".plan-offer").length===2')
                await activate(host,mode==='modal'?'Close':'Back')
                await wait('!document.querySelector(".plan-panel")')
                await evaluate('window.fixturePlan.plugins[0].pages[0].presentation="inline",document.querySelector("[data-avatar]").click()')
                await activate(host,'Preferences')
                await activate(host,'Plan')
                await wait('document.querySelector(".plan-offer")')
            }
            // Replace the whole declaration, including its label and controls,
            // while the same account stays open. Only read-only refreshes run.
            await evaluate(`Object.assign(window.fixturePlan.plugins[0].pages[0],{
                title:'My allowances',tab:'Limits',icon:'book',
                sections:[{component:'usage-meter',source:'account.storage',format:'bytes',title:'Archive'}]
            })&&true`)
            await evaluate('document.querySelector(".plan-panel .refresh-action").click()')
            await wait('document.querySelector(".plan-panel")?.innerText.includes("Archive")')
            assert.equal(await evaluate('document.querySelectorAll(".plan-metric").length'),1)
            assert.equal(await evaluate('document.querySelectorAll(".plan-offers,.plan-panel button:not(.refresh-action)").length'),0)
            await wait('document.querySelector(".pref-tabs")?.innerText.includes("Limits")')
            if(process.argv.includes('--capture')){
                await capture('dist/review/limited-'+(call?'chrome':'firefox')+'.png')
            }
            await evaluate('(window.fixturePlan.plugins=[]),document.querySelector(".plan-panel .refresh-action").click()')
            await wait('!document.querySelector(".plan-panel") && !document.querySelector(".pref-tabs")?.innerText.includes("Limits")')
            await activate(host,'Cancel')
            await wait('location.pathname==="/campaigns"')
        })
    }
})
console.log('Managed plan discovery, responsive layout and quota warnings passed')
