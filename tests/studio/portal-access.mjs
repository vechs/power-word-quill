import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'
import {setTimeout as delay} from 'node:timers/promises'

for (const browser of process.argv.includes('--firefox')?[withFirefox]:[withBrowser]){
    await serve(null,url=>browser(url,async({evaluate,wait,call,capture})=>{
        await wait('document.querySelector("#pwq-reader form")')
        assert.equal(await evaluate('document.querySelector("form input[type=password]").autocomplete'),'current-password')
        assert.equal(await evaluate('document.querySelector("form input[name=username]").autocomplete'),'username')
        await evaluate(`(()=>{
            const form=document.querySelector('form')
            for(const el of form.querySelectorAll('input')) el.value='demo'
            form.requestSubmit()
        })()`)
        await wait('document.querySelector("canvas article")')
        await delay(500)
        if(call){
            const {nodes}=await call('Accessibility.getFullAXTree')
            const roles={}
            for(const {role,ignored} of nodes)if(!ignored)roles[role.value]=(roles[role.value]||0)+1
            console.log(roles)
            assert(roles.button>10 && roles.heading>=2 && roles.article===12 && roles.searchbox===1)
        }

        await evaluate('document.getElementById("pwq-switch").click()')
        await wait('document.querySelector("#pwq-reader article")')
        const press=label=>evaluate(`[...document.querySelectorAll('#pwq-reader button')].find(b=>b.textContent===${JSON.stringify(label)}).click()`)
        await press('Edit')
        await wait('document.querySelector("#pwq-reader [role=dialog]")')
        await press('Close')
        await wait('document.querySelector("#pwq-reader article")')
        await capture('dist/access-'+browser.name+'.png')
        await evaluate('document.getElementById("pwq-switch").click()')
        await wait('document.querySelector("canvas article")')
        console.log('HTML-in-Canvas support',await evaluate('["layoutSubtree" in HTMLCanvasElement.prototype, typeof CanvasRenderingContext2D.prototype.drawElementImage]'))
    }))
}
