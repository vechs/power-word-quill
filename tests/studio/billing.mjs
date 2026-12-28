// Exercise real hybrid controls with a synthetic capabilities response.
// Never open a payment session. Verify checkout transport in billing-host.mjs.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,withPreviews} from './portal-host.mjs'
process.env.PWQ_PORTAL_DIR='dist/hybrid'
const data={
    version:1, deployment:'managed', tier:'Voyager',
    storage:{limit_bytes:10000000000,used_bytes:9876543210},
    campaigns:{limit:null,owned:11},
    intelligence:{monthly_bytes:0,used_bytes:0,monthly_usd_micros:0,used_usd_micros:0},
    capabilities:{billing:true},
    billing:{portal:true,status:'grace',grace_until:'2027-04-08T00:00:00Z',plans:[
        {tier:'Explorer',storage_gb:29,campaigns:45,monthly_bytes:1500000,monthly_usd_micros:3500000,relay:true,wizard:true,checkout:true},
        {tier:'Navigator',storage_gb:83,campaigns:null,monthly_bytes:4500000,monthly_usd_micros:6500000,relay:true,wizard:true,api:true,mcp:true,checkout:true}
    ]}
}
await withPreviews(async(url,_,pass)=>{
    for(const browser of [withBrowser,...(process.argv.includes('--firefox')?[withFirefox]:[])]){
        await browser(url,async host=>{
            const {evaluate,wait,capture,call}=host
            await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
            await evaluate(`(()=>{
                const fetch=window.fetch
                window.fetch=(url,...args)=>{
                    const path=new URL(url,location.origin).pathname
                    if(path==='/api/v1/capabilities')return Promise.resolve(Response.json(${JSON.stringify(data)}))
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
            assert.equal(await evaluate('document.querySelector(".quota-warning").textContent'),'Nearing limit')
            assert.equal(await evaluate('document.querySelector(".plan-offer button").disabled'),false)
            assert.equal(await evaluate('document.querySelector(".plan-panel").innerText.includes("Unlimited")'),true)
            assert.equal(await evaluate('location.pathname'),'/preferences')
            if(browser===withBrowser){
                for(const width of [1440,390]){
                    await call('Emulation.setDeviceMetricsOverride',{width,height:900,deviceScaleFactor:1,mobile:false})
                    await wait('window.innerWidth==='+width+' && document.querySelector(".plan-panel")')
                    await evaluate('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
                    assert.ok(await evaluate('document.querySelector(".plan-panel").scrollWidth<=document.querySelector(".plan-panel").clientWidth'))
                    if(process.argv.includes('--capture')){
                        await mkdir('dist/review',{recursive:true})
                        await capture('dist/review/plan-'+width+'.png')
                    }
                }
            }
            await activate(host,'General')
            await wait('!document.querySelector(".plan-panel")')
            await activate(host,'Plan')
            await wait('document.querySelector(".plan-offer button")')
            await activate(host,'Done')
            await wait('location.pathname==="/campaigns"')
        })
    }
})
console.log('Managed plan discovery, responsive layout and quota warnings passed')
