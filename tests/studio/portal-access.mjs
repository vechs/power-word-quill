import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve} from './portal-host.mjs'
import {setTimeout as delay} from 'node:timers/promises'

for (const browser of process.argv.includes('--firefox')?[withFirefox]:[withBrowser]){
    await serve(null,url=>browser(url,async({evaluate,wait,call,capture,key,accessible})=>{
        const enter=async()=>{
            if(key)return key('\uE007')
            for(const type of ['keyDown','keyUp']){
                await call('Input.dispatchKeyEvent',{type,key:'Enter',code:'Enter',windowsVirtualKeyCode:13,
                    text:type==='keyDown'?'\r':''})
            }
        }
        await wait('document.querySelector("#pwq-reader form")')
        assert.equal(await evaluate('document.querySelector("form input[type=password]").autocomplete'),'current-password')
        assert.equal(await evaluate('document.querySelector("form input[name=username]").autocomplete'),'username')
        assert.equal(await evaluate('document.querySelector("canvas")===null'),true)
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
            assert(roles.button>10 && roles.heading>=2 && roles.article===12)
            // Find now includes keyboard-operated suggestions. Distinguish
            // the editable combobox from the session chooser in the AX tree.
            assert.equal(nodes.filter(n=>!n.ignored && n.role.value==='combobox' &&
                n.name?.value==='Find dialogue, speakers or actors').length,1)
        }

        await evaluate('document.getElementById("pwq-switch").focus()')
        await enter()
        await wait('document.querySelector("#pwq-reader article")')
        if(accessible)assert.deepEqual(await accessible('#pwq-reader article button'),{role:'button',name:'Edit'})
        const press=label=>evaluate(`[...document.querySelectorAll('#pwq-reader button')].find(b=>b.textContent===${JSON.stringify(label)}).click()`)
        await evaluate('document.querySelector("#pwq-reader article button").focus()')
        await enter()
        await wait('document.querySelector("#pwq-reader [role=dialog]")')
        await press('Close')
        await wait('document.querySelector("#pwq-reader article")')
        assert.equal(await evaluate('document.activeElement.textContent'),'Edit')
        await capture('dist/access-'+browser.name+'.png')
        await evaluate('document.getElementById("pwq-switch").focus()')
        await enter()
        await wait('document.querySelector("canvas article")')
    }))
}
