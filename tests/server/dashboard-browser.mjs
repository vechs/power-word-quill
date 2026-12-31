// Synthetic test key from stdin only, never a user credential.
import {withBrowser} from '../studio/browser.mjs'
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
const [base,workspace,target]=process.argv.slice(2)
const key=readFileSync(0,'utf8')
await withBrowser(base,async({wait,evaluate,capture,call})=>{
    await wait('document.querySelector("#login")?.onsubmit!=null')
    await evaluate(`document.querySelector('#key').value=${JSON.stringify(key)};document.querySelector('#login').requestSubmit()`)
    await wait('!document.querySelector("#app").hidden')
    assert.ok(await evaluate(`['lock','refresh'].every(id=>{
        const button=document.getElementById(id)
        return button.querySelector('svg[aria-hidden=true]') && button.title===button.getAttribute('aria-label')
    })`))
    assert.ok(await evaluate(`document.querySelector('#health').textContent.includes('2 / 3')
        && document.querySelector('#queues').textContent.includes('Scheduled2')
        && document.querySelector('#queues').textContent.includes('Overdue1')`))
    async function size(width,height){
        await call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false})
        assert.ok(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
    }
    async function screenshot(name){
        for(const width of [320,390,720,1024,1360]){
            await size(width,940)
            assert.ok(await evaluate(`new Set([...document.querySelectorAll('#health .number')].map(e=>e.offsetTop)).size===1`))
            if(width===1360)assert.ok(await evaluate(`new Set([...document.querySelectorAll('#queues dd')].map(e=>e.offsetTop)).size===1`))
            if(process.env.PWQ_CONSOLE_CAPTURE&&[390,1360].includes(width)){
                const height=await evaluate('Math.max(document.body.scrollHeight+32,760)')
                await size(width,height)
                await capture(process.env.PWQ_CONSOLE_CAPTURE+name+'-'+width+'.png')
            }
        }
    }
    await screenshot('')
    // Simulate an unavailable pool and a saturated writer in this browser only.
    await evaluate(`window.fetchActual=fetch
        window.fetch=async(...args)=>{
            const response=await window.fetchActual(...args)
            const data=await response.json()
            data.pools.push({name:'west',ready:false})
            data.database={connected:93,capacity:100}
            data.support=false
            return Response.json(data)
        }
        document.querySelector('#refresh').click()`)
    await wait('!document.querySelector("#poolHint").hidden')
    assert.ok(await evaluate('document.querySelector("#tools").hidden && !!document.querySelector("#health .warn")'))
    await screenshot('-warning')
    await evaluate(`window.fetch=window.fetchActual;document.querySelector('#refresh').click()`)
    await wait('!document.querySelector("#tools").hidden')
    await evaluate(`document.querySelector('#workspace').value=${JSON.stringify(workspace)};document.querySelector('#target').value=${JSON.stringify(target)};document.querySelector('#lookup').requestSubmit()`)
    await wait('document.querySelector("#details .number")')
    assert.equal(await evaluate('document.querySelector("#key").value'), '')
    assert.equal(await evaluate('document.querySelector("#details").textContent.includes("private")'),false)
    for(const width of [1360,390]){
        await size(width,940)
        assert.ok(await evaluate('["workspace","target"].every(id=>{const s=document.getElementById(id);return s.scrollWidth<=s.clientWidth})'))
    }
    await evaluate(`document.querySelector('#notice').textContent='Keep this decision'
        document.querySelector('#health').replaceChildren()
        document.dispatchEvent(new Event('visibilitychange'))`)
    await wait('document.querySelector("#health .number")')
    assert.equal(await evaluate('document.querySelector("#notice").textContent'),'Keep this decision')
    assert.ok(await evaluate('document.querySelector("#details .number")!==null'))
    await evaluate(`window.fetch=async()=>new Response(null,{status:503})
        document.dispatchEvent(new Event('visibilitychange'))`)
    await wait('!document.querySelector("#stale").hidden')
    assert.ok(await evaluate(`document.querySelector('#health .number') && document.querySelector('#time').textContent
        && document.querySelector('#notice').textContent==='Keep this decision'`))
    // A pending probe from a previous unlock may never repaint the dashboard.
    await evaluate(`window.fetch=()=>new Promise(resolve=>{window.lateResponse=resolve})
        document.querySelector('#refresh').click()
        document.querySelector('#lock').click()
        window.lateResponse(Response.json({support:true}))
        new Promise(resolve=>setTimeout(resolve,0))`)
    assert.ok(await evaluate('document.querySelector("#app").hidden && !document.querySelector("#refresh").disabled'))
    assert.ok(await evaluate(`['queues','pools','health','time'].every(id=>!document.getElementById(id).textContent)`))
    assert.equal(await evaluate('document.querySelector("#details").textContent'), '')
    assert.equal(await evaluate('document.querySelector("#target").value'), '')
})
