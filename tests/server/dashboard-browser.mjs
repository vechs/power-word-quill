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
    await wait('document.querySelector("#features").textContent.includes("PWQ_SMTP_FROM")')
    assert.ok(await evaluate("!document.querySelector('#features').textContent.includes('DO_NOT_DISCLOSE')"))
    await wait('document.querySelector("#catalogue-list").textContent.includes("Synthetic volume")')
    assert.ok(await evaluate(`(()=>{
        const filter=document.querySelector('#catalogue-query'),section=document.querySelector('#catalogue')
        section.open=true
        filter.value='No such title'
        filter.dispatchEvent(new Event('input'))
        const hidden=section.textContent.includes('No matching decisions.')
        filter.value=''
        filter.dispatchEvent(new Event('input'))
        section.open=false
        return hidden && section.textContent.includes('Synthetic volume')
    })()`))
    assert.ok(await evaluate(`['lock','refresh','export'].every(id=>{
        const button=document.getElementById(id)
        return button.querySelector('svg[aria-hidden=true]') && button.title===button.getAttribute('aria-label')
    })`))
    assert.ok(await evaluate(`document.querySelector('#health').textContent.includes('2 / 3')
        && document.querySelector('#queues').textContent.includes('Scheduled2')
        && document.querySelector('#queues').textContent.includes('Overdue1')`))
    assert.ok(await evaluate(`document.querySelector('#guidance').textContent.includes('Expired job leases') &&
        document.querySelector('#guidance').textContent.includes('Interrupted intelligence runs')`))
    // Capture the actual export without saving anything to the browser profile.
    const exported=await evaluate(`(async()=>{
        const original=HTMLAnchorElement.prototype.click,create=URL.createObjectURL
        let file, name
        try{
            HTMLAnchorElement.prototype.click=function(){name=this.download}
            URL.createObjectURL=blob=>{file=blob;return create(blob)}
            document.querySelector('#export').click()
            return [name,JSON.parse(await file.text())]
        }finally{HTMLAnchorElement.prototype.click=original;URL.createObjectURL=create}
    })()`)
    assert.equal(exported[0],'PWQ-health.json')
    assert.deepEqual(exported[1].pools,{ready:1,total:1})
    assert.equal(exported[1].inference.expired,3)
    assert.equal(exported[1].intelligence.overdue,1)
    for(const name of [workspace,target,key,'east','private','127.0.0.1'])
        assert(!JSON.stringify(exported).includes(name))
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
    // Required services have no pause button. A dismissed dialog changes nothing.
    await evaluate("document.querySelector('#plugins').open=true")
    const optional=`document.querySelector('[data-plugin="compass"]')`
    assert.equal(await evaluate('document.querySelectorAll("#plugin-list button").length'),1)
    for(const [answer,label] of [['no','Pause'],['yes','Resume'],['yes','Pause']]){
        await evaluate(optional+'.click()')
        await wait('document.querySelector("dialog").open')
        await evaluate(`document.querySelector('dialog').close('${answer}')`)
        await wait(`${optional}?.textContent==='${label}'`)
    }
    await screenshot('')
    await evaluate("document.querySelector('#plugins').open=false")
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
    assert.equal(await evaluate('document.querySelectorAll("#plugin-list button").length'),0)
    assert.ok(await evaluate('document.querySelector("#tools").hidden && !!document.querySelector("#health .warn")'))
    assert.ok(await evaluate(`document.querySelector('#guidance').textContent.includes('Writer near capacity')
        && document.querySelector('#guidance').textContent.includes('Pool unavailable')`))
    assert.ok(await evaluate(`document.querySelectorAll('#samples tr').length>=2 &&
        document.querySelector('#samples tr').textContent.includes('93%')`))
    await evaluate("document.querySelector('#trend').open=true")
    await screenshot('-warning')
    await evaluate(`window.fetch=window.fetchActual;document.querySelector('#refresh').click()`)
    await wait('!document.querySelector("#tools").hidden')
    // Populate the in-memory trend with synthetic readings only. Exercise
    // the cap, older samples and support navigation on the same screen.
    await evaluate(`for(let i=20;i>=0;i--)sample({
        captured:new Date(Date.now()-i*30000),database:{connections:i<3?92+i:66+i,capacity:100},
        pools:{ready:i<2?2:3,total:3},inference:{waiting:i%5},intelligence:{waiting:1}
    })`)
    assert.equal(await evaluate("document.querySelector('#samples').childElementCount"),20)
    for(const width of [320,390,720,1360]){
        await size(width,820)
        await evaluate("document.querySelector('#trend').scrollIntoView()")
        assert.ok(await evaluate(`(()=>{
            const box=document.querySelector('#history')
            const first=document.querySelector('#samples tr')
            return box.scrollHeight>box.clientHeight && box.clientHeight<=288
                && box.scrollWidth<=box.clientWidth && box.tabIndex===0
                && first.querySelectorAll('.warn svg[aria-hidden=true]').length===2
                && first.querySelector('.sr').textContent.includes('Writer near capacity')
                && !document.querySelector('#samples tr:last-child .warn')
                && document.querySelector('#tools h2').getBoundingClientRect().bottom<innerHeight
        })()`))
        if(process.env.PWQ_CONSOLE_CAPTURE&&[390,1360].includes(width)){
            await capture(process.env.PWQ_CONSOLE_CAPTURE+'-trend-'+width+'.png')
        }
    }
    await evaluate("document.querySelector('#history').focus({preventScroll:true})")
    await call('Input.dispatchKeyEvent',{type:'keyDown',key:'PageDown',code:'PageDown',windowsVirtualKeyCode:34})
    await call('Input.dispatchKeyEvent',{type:'keyUp',key:'PageDown',code:'PageDown',windowsVirtualKeyCode:34})
    await wait("document.querySelector('#history').scrollTop>10")
    assert.ok(await evaluate(`Math.abs(document.querySelector('#trend th').getBoundingClientRect().top
        -document.querySelector('#history').getBoundingClientRect().top)<1`))
    assert.ok(await evaluate(`(()=>{
        const region=document.querySelector('#history')
        region.scrollTop=75
        const anchor=document.querySelector('#samples').children[4]
        const before=anchor.getBoundingClientRect().top
        sample({captured:new Date(),database:{connections:1,capacity:8},pools:{ready:1,total:1},
            inference:{waiting:0},intelligence:{waiting:0}})
        return Math.abs(before-anchor.getBoundingClientRect().top)<=1
    })()`))
    await evaluate("document.querySelector('#trend').open=false;scrollTo(0,0)")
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
    assert.ok(await evaluate('document.querySelector("#export").disabled'))
    // A pending probe from a previous unlock may never repaint the dashboard.
    await evaluate(`window.fetch=()=>new Promise(resolve=>{window.lateResponse=resolve})
        document.querySelector('#refresh').click()
        document.querySelector('#lock').click()
        window.lateResponse(Response.json({support:true}))
        new Promise(resolve=>setTimeout(resolve,0))`)
    assert.ok(await evaluate('document.querySelector("#app").hidden && !document.querySelector("#refresh").disabled'))
    assert.ok(await evaluate(`['queues','pools','health','time','guidance','status','samples','features','plugin-list'].every(id=>!document.getElementById(id).textContent)`))
    assert.equal(await evaluate('document.querySelector("#details").textContent'), '')
    assert.equal(await evaluate('document.querySelector("#target").value'), '')
})
