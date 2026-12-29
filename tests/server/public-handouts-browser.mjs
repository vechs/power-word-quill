// Only fed by the disposable public_handouts.py fixture over stdin.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {withBrowser} from '../studio/browser.mjs'
import {withFirefox} from '../studio/firefox.mjs'
const {roots,code}=JSON.parse(readFileSync(0,'utf8'))
for (const [i,launch] of [withBrowser,withFirefox].entries()) {
    const root=roots[i]
    assert.match(root,/^http:\/\/127\.0\.0\.1:\d+(\/tools\/pwq)?$/)
    await launch(root+'/handout#'+code,async ({evaluate,wait,visit})=>{
        await wait('document.querySelector("h1").textContent==="The tide <img>"')
        assert.ok(await evaluate('location.href')===root+'/handout')
        assert.ok(await evaluate('!document.querySelector("article img,article script,button,a,input")'))
        assert.ok(await evaluate('!sessionStorage.length && !localStorage.length && !document.cookie'))
        assert.equal(await evaluate('document.querySelector(".note-prose").textContent'),'First bell\n\n<script>hidden()</script>')
        assert.ok(await evaluate('document.querySelector("article").scrollWidth<=innerWidth'))
        await visit(root+'/handout?again=1')
        await wait('document.querySelector("h1").textContent==="Handout unavailable"')
        assert.ok(await evaluate('location.href')===root+'/handout')
    })
}
console.log('Standalone reader and fragment removal passed in Chromium and Firefox')
