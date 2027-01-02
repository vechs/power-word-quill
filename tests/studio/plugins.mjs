// Use the example manifest and real account endpoint in a disposable database.
import assert from 'node:assert/strict'
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises'
import {resolve,join} from 'node:path'
import {tmpdir} from 'node:os'
import {seed} from './session-fixture.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,withPreviews} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR||='dist/hybrid'
const dir=await mkdtemp(join(tmpdir(),'pwq-ui-plugin-'))
const path=join(dir,'registry.yaml')
const field=name=>`[...document.querySelectorAll('main label')].find(label=>label.querySelector('span')?.textContent===${JSON.stringify(name)})?.querySelector('input,select,button[role=combobox]')`
const page='Reading preferences · Session digest'
async function open(host){
    await activate(host,page)
    await host.wait(field('Closing line'))
    assert.equal(await host.evaluate('location.pathname'),'/preferences')
}
async function login({evaluate,wait},pass){
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const form=document.querySelector('#pwq-reader form')
        form.elements.username.value='admin'
        form.elements.password.value=${JSON.stringify(pass)}
        form.requestSubmit()
    })()`)
    await wait('location.pathname==="/campaigns" && document.querySelector("[data-avatar]")')
}
async function dashboards(url,pass,browser){
    await browser(url,async host=>{
        const {wait,visit,evaluate,capture,call}=host
        await login(host,pass)
        async function check(page,heading,metric){
            await wait('document.querySelector(".plugin-summary")?.innerText.includes('+JSON.stringify(heading)+')')
            const card=await evaluate('document.querySelector(".plugin-summary").innerText')
            assert(card.includes(metric)&&/\b1\b/.test(card),card)
            for(const width of call ? [1200,390,320] : [null]){
                if(call)await call('Emulation.setDeviceMetricsOverride',{width,height:850,deviceScaleFactor:1,mobile:false})
                await wait('document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll(".plugin-summary")].every(c=>c.scrollWidth<=c.clientWidth+1)')
                if(process.argv.includes('--capture')){
                    await capture('dist/review/'+page+'-'+(width||'firefox')+'.png')
                }
            }
        }
        await visit(url+'sessions')
        await wait('document.querySelector(".campaign-picker .tool-icon")')
        await evaluate('document.querySelector(".campaign-picker .tool-icon").click()')
        await check('campaign','At the table','Available sessions')
        await activate(host,'Open notebook')
        await wait('location.pathname==="/notebook"')
        await visit(url+'workspace-admin')
        await check('workspace','Library overview','Visible campaigns')
    })
}
async function contributions(url,pass,browser){
    await browser(url,async host=>{
        const {evaluate,visit,capture,call,wait}=host
        await login(host,pass)
        await visit(url+'journal')
        const pathname=await evaluate('location.pathname')
        const modal='document.querySelector("[role=dialog]")'
        async function check(name,width){
            await wait('document.documentElement.scrollWidth <= innerWidth && location.pathname==='+JSON.stringify(pathname))
            if(process.argv.includes('--capture')){
                await capture('dist/review/'+name+'-'+(width||'firefox')+'.png')
            }
        }
        for(const width of call ? [1280,390,320] : [null]){
            if(call)await call('Emulation.setDeviceMetricsOverride',{width,height:850,deviceScaleFactor:1,mobile:false})
            await wait('document.querySelector("[data-knowledge-nav]")?.textContent.includes("Table tips")')
            if(process.argv.includes('--capture')){
                await wait('document.fonts.status==="loaded" && document.querySelector("main").innerText.includes("Journal")')
                await check('plugin-journal',width)
            }
            if(width && width<600){
                await activate(host,'Menu')
                await wait(modal+'?.textContent.includes("Field guide")')
            }
            await activate(host,'Field guide')
            await wait('document.querySelector("main h1")?.textContent==="Field guide" && document.querySelector("main").textContent.includes("one unanswered question")')
            await check('plugin-workspace',width)
            await activate(host,'Back')
            await wait('document.querySelector("[data-knowledge-nav]")?.textContent.includes("Table tips")')
            await activate(host,'Table tips')
            await wait(modal+'?.textContent.includes("shared journal entry")')
            await check('plugin-modal',width)
            await activate(host,'Close')
            await wait('!'+modal)
            await evaluate('document.querySelector("[data-avatar]").click()')
            await wait('document.querySelector("[data-account-menu]")?.textContent.includes("Table tips")')
            await evaluate('[...document.querySelectorAll("[data-account-menu] button")].find(b=>b.textContent==="Table tips").click()')
            await wait(modal+'?.textContent.includes("shared journal entry")')
            await activate(host,'Close')
            await wait('!'+modal)
        }
    })
}
async function test(url,pass,browser){
    await browser(url,async host=>{
        const {evaluate,wait,capture,call}=host
        await login(host,pass)
        await evaluate('document.querySelector("[data-avatar]").click()')
        await activate(host,'Preferences')
        await open(host)
        const closing='See you at the table'
        if(browser===withBrowser){
            await evaluate(field('Include a summary')+'.click()')
            await evaluate(`(()=>{
                const field=${field('Frequency')}
                if(field.matches('[role=combobox]')){
                    field.click()
                    field.nextElementSibling.querySelector('[data-option-value="Monthly"]').click()
                }else{
                    field.value='Monthly'
                    field.dispatchEvent(new Event('change',{bubbles:true}))
                }
            })()`)
            await evaluate(`(()=>{
                const input=${field('Closing line')}
                input.value=${JSON.stringify(closing)}
                input.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            await activate(host,'Save')
            await open(host)
        }
        assert.equal(await evaluate(field('Include a summary')+'.checked'),true)
        assert.equal(await evaluate(field('Frequency')+'.value'),'Monthly')
        assert.equal(await evaluate(field('Closing line')+'.value'),closing)
        for(const width of call ? [1200,390] : [null]){
            if(call)await call('Emulation.setDeviceMetricsOverride',{width,height:800,deviceScaleFactor:1,mobile:false})
            await wait('document.documentElement.scrollWidth <= innerWidth')
            if(process.argv.includes('--capture')){
                await mkdir('dist/review',{recursive:true})
                await capture('dist/review/plugin-'+(width||'firefox')+'.png')
            }
        }
        await activate(host,'Back')
        await wait('document.querySelector("main h1")?.textContent==="Preferences"')
    })
}
try{
    await writeFile(path,`directory: ${JSON.stringify(resolve(process.env.PWQ_EXAMPLE_DIR||'plugins/examples'))}
installed:
  - id: reading
    manifest: reading/plugin.yaml
    enabled: true
  - id: compass
    manifest: compass/plugin.yaml
    enabled: true
`)
    await withPreviews(async(url,_,pass)=>{
        const browsers=process.argv.includes('--firefox')?[withBrowser,withFirefox]:[withBrowser]
        // Compare the same empty library in both hosts before seeding a campaign.
        const inline=process.argv.includes('--slots-only')?[]:browsers
        for(const browser of inline)await test(url,pass,browser)
        await seed(url,pass,[])
        for(const browser of inline)await dashboards(url,pass,browser)
        for(const browser of browsers)await contributions(url,pass,browser)
    },{PWQ_PLUGIN_REGISTRY:path})
}finally{
    await rm(dir,{recursive:true,force:true})
}
console.log('Verified plugin navigation and presentations')
