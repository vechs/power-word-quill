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
    await evaluate(`document.querySelector('#workspace').value=${JSON.stringify(workspace)};document.querySelector('#target').value=${JSON.stringify(target)};document.querySelector('#lookup').requestSubmit()`)
    await wait('document.querySelector("#details .number")')
    assert.equal(await evaluate('document.querySelector("#key").value'), '')
    assert.equal(await evaluate('document.querySelector("#details").textContent.includes("private")'),false)
    for(const width of [1360,390]){
        await call('Emulation.setDeviceMetricsOverride',{width,height:940,deviceScaleFactor:1,mobile:false})
        assert.ok(await evaluate('document.documentElement.scrollWidth<=innerWidth'))
        assert.ok(await evaluate('["workspace","target"].every(id=>{const s=document.getElementById(id);return s.scrollWidth<=s.clientWidth})'))
        if(process.env.PWQ_CONSOLE_CAPTURE)await capture(process.env.PWQ_CONSOLE_CAPTURE+'-'+width+'.png')
    }
    await evaluate(`document.querySelector('#notice').textContent='Keep this decision'
        document.querySelector('#health').replaceChildren()
        document.dispatchEvent(new Event('visibilitychange'))`)
    await wait('document.querySelector("#health .number")')
    assert.equal(await evaluate('document.querySelector("#notice").textContent'),'Keep this decision')
    assert.ok(await evaluate('document.querySelector("#details .number")!==null'))
    await evaluate('document.querySelector("#lock").click()')
    assert.equal(await evaluate('document.querySelector("#details").textContent'), '')
    assert.equal(await evaluate('document.querySelector("#target").value'), '')
})
