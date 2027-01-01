// Exercise the shared account UI with disposable browser profiles, databases
// and demo data. Set PWQ_PORTAL_DIR to test just one built renderer.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {activate,withPreviews} from './portal-host.mjs'

const avatar='document.querySelector("header button[data-avatar]")'
const page='document.querySelector("main h1")?.textContent==="Preferences"'
const field=name=>name.endsWith(' Hotkey')
    ?`document.querySelector('[data-shortcut] tbody tr:first-child td:nth-of-type(${name==='Primary Hotkey'?1:2}) input')`
    :`[...document.querySelectorAll('main label')].find(label=>label.querySelector('span')?.textContent===${JSON.stringify(name)})?.querySelector('input,select,button[role=combobox]')`

async function login({wait,evaluate},name,password){
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    assert.equal(await evaluate(avatar+'.textContent'),'?')
    await evaluate(avatar+'.click()')
    const signIn='document.querySelector("header [data-account-menu] button")'
    await wait(signIn+'?.textContent==="Sign in"')
    await evaluate(signIn+'.click()')
    await wait('document.activeElement===document.querySelector("form input[name=username]")')
    await evaluate(`(()=>{
        const f=document.querySelector('#pwq-reader form')
        f.elements.username.value=${JSON.stringify(name)}
        f.elements.password.value=${JSON.stringify(password)}
        f.requestSubmit()
    })()`)
}

async function open(host){
    const {wait,evaluate}=host
    await wait(avatar+'?.textContent && '+avatar+'.textContent!=="?" && document.querySelector("main")')
    if(await evaluate('document.body.dataset.demo==="false"'))
        await wait("performance.getEntriesByType('resource').some(r=>new URL(r.name).pathname.endsWith('/catalog'))")
    await wait('document.querySelector("body.hybrid #pwq-reader, body > canvas")')
    // The full renderer publishes the same controls via its keyboard view.
    if(!await evaluate('!!document.querySelector("#pwq-reader")'))
        await evaluate('document.querySelector("#pwq-switch").click()')
    const bar='[data-section-tabs] > button[aria-pressed]'
    const tabs=await evaluate(`[...document.querySelectorAll('${bar}')].map(b=>b.textContent)`)
    await evaluate(avatar+'.click()')
    await activate(host,'Preferences')
    await wait(page)
    if(tabs.length)assert.deepEqual(await evaluate(`[...document.querySelectorAll('${bar}')].map(b=>b.textContent)`),tabs,
        'Preferences retains the current campaign destinations')
    assert.equal(await evaluate('!!document.querySelector("[role=dialog]")'),false)
    assert.deepEqual(await evaluate('[...document.querySelectorAll("[data-preferences] > [data-row] button, [data-pref-tabs] button")].map(b=>b.textContent)'),
        ['Cancel','Save','General','Theme','Hotkeys','Playback'])
    await activate(host,'General')
    await wait(field('Language'))
}
async function set({wait,evaluate},name,value){
    await wait(field(name))
    await evaluate(`(()=>{
        const f=${field(name)}
        if(f.type==='checkbox')f.click()
        else if(f.matches('[role=combobox]')){
            f.click()
            const options=[...f.nextElementSibling.querySelectorAll('[data-option-value]')]
            options.find(o=>o.dataset.optionValue===${JSON.stringify(value)}).click()
        }else{
            f.value=${JSON.stringify(value)}
            f.dispatchEvent(new Event(f.matches('select')?'change':'input',{bubbles:true}))
        }
    })()`)
    await check({wait,evaluate},name,value)
}
async function check({wait,evaluate},name,value){
    await wait(field(name))
    assert.equal(await evaluate(field(name)+(typeof value==='boolean'?'.checked':'.value')),value,name)
}
async function close(host,label){
    await activate(host,label)
    await host.wait('!('+page+')')
}
async function zoom(host,ui,text){
    await check(host,'Interface text zoom',ui)
    await check(host,'Transcript text zoom',text)
}

async function capture(host,browser,section){
    if(!process.argv.includes('--capture'))return
    const hybrid=await host.evaluate('document.body.classList.contains("hybrid")')
    await mkdir('dist/review',{recursive:true})
    if(host.call){
        const resize=height=>host.call('Emulation.setDeviceMetricsOverride',{width:1200,height,deviceScaleFactor:1,mobile:false})
        await resize(900)
        const bottom=await host.evaluate('document.querySelector("[data-preferences]").getBoundingClientRect().bottom')
        await resize(Math.max(780,Math.ceil(bottom+60)))
    }
    await delay(150)
    await host.capture('dist/review/'+browser+'-'+(hybrid?'hybrid':'portal')+'-preferences-'+section+'.png')
}

async function edit(host,browser){
    await open(host)
    assert.equal(await host.evaluate('document.querySelectorAll("[role=tab][data-glyph]").length'),4)
    await capture(host,browser,'general')
    await host.evaluate('document.querySelector("[role=tab][aria-selected=true]").focus()')
    for(const [key,title] of [['ArrowRight','Theme'],['End','Playback'],['Home','General']]){
        await host.evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:'${key}'}))`)
        await host.wait(`document.activeElement.matches('[role=tab][aria-selected=true]') && document.activeElement.textContent==='${title}'`)
    }
    await set(host,'Colour vision','monochrome')
    await set(host,'Interface text zoom','115')
    await close(host,'Cancel')
    await open(host)
    await check(host,'Colour vision','')
    await zoom(host,'100','100')
    await set(host,'Language','en')
    await set(host,'Default sharing','campaign')
    await set(host,'Colour vision','deuteranopia')
    await set(host,'Submit edits with','true')
    await set(host,'Reduce motion',true)
    if(process.argv.includes('--capture')){
        await host.evaluate(field('Colour vision')+'.click()')
        await capture(host,browser,'picker')
        await host.evaluate(field('Colour vision')+'.click()')
    }
    await set(host,'Interface text zoom','110')
    await set(host,'Transcript text zoom','125')
    await activate(host,'Theme')
    await host.wait('document.querySelectorAll("[data-theme-preview]").length===2')
    await capture(host,browser,'theme')
    await host.evaluate('document.querySelector("[data-theme-column]:first-child button").click()')
    await host.wait('document.querySelector("[data-theme-column]:first-child button[aria-pressed=true]")')
    await set(host,'Colour theme','Custom')
    await host.wait('document.querySelectorAll("[data-theme-ink] input[type=color]").length===8')
    await capture(host,browser,'custom')
    const colour='document.querySelectorAll("[data-theme-ink] input[type=color]")[2]'
    await host.evaluate(`(()=>{const f=${colour};f.value='#aabbcc';f.dispatchEvent(new Event('input',{bubbles:true}))})()`)
    await check(host,'D20','#aabbcc')
    await set(host,'D20','#FECD00')
    assert.equal(await host.evaluate(colour+'.value'),'#fecd00')
    await host.wait('document.querySelector("[data-theme-preview][data-current]").style.getPropertyValue("--pwq-die").trim().toLowerCase()==="#fecd00"')
    await activate(host,'Hotkeys')
    await host.wait('document.querySelectorAll("[data-shortcut] tbody tr").length===19')
    assert.deepEqual(await host.evaluate('[...document.querySelectorAll("[data-shortcut] thead th")].map(e=>e.textContent)'),['Action','Primary Hotkey','Alternate Hotkey'])
    assert(await host.evaluate(`[...document.querySelectorAll('[data-shortcut] input')].every(el=>el.getAttribute('aria-labelledby').split(' ').every(id=>document.getElementById(id)?.textContent))`))
    await set(host,'Alternate Hotkey','X')
    await capture(host,browser,'hotkeys')
    await activate(host,'Playback')
    await host.wait(field('Skip back'))
    await capture(host,browser,'playback')
    await set(host,'Skip back','0')
    await activate(host,'Save')
    await host.wait('document.querySelector("[role=alert]")?.textContent.includes("300")')
    assert(await host.evaluate(page))
    await set(host,'Skip back','17')
    await close(host,'Save')
}

async function saved(host,local){
    // Verify the saved appearance takes effect before reopening Preferences,
    // as opening that page would fetch the profile a second time.
    await host.wait('document.querySelector("[data-reduce-motion] main")')
    const [ui,dialogue]=await host.evaluate(`['--pwq-body','--pwq-dialogue'].map(prop=>
        parseFloat(document.querySelector('[data-reduce-motion]').style.getPropertyValue(prop)))`)
    assert(ui>0 && dialogue>0)
    assert(Math.abs(ui/dialogue-(local?110/125:1))<0.001)
    await open(host)
    await check(host,'Language','en')
    await check(host,'Default sharing','campaign')
    await check(host,'Colour vision','deuteranopia')
    await check(host,'Submit edits with','true')
    await check(host,'Reduce motion',true)
    await zoom(host,local?'110':'100',local?'125':'100')
    await activate(host,'Theme')
    await host.wait('document.querySelector("[data-theme-column]:first-child [data-theme-preview][data-current]")')
    await check(host,'Colour theme','Custom')
    await check(host,'D20','#FECD00')
    await activate(host,'Hotkeys')
    await check(host,'Primary Hotkey','Space')
    await check(host,'Alternate Hotkey','X')
    await activate(host,'Playback')
    await check(host,'Skip back','17')
    await close(host,'Cancel')
}

const paths=process.env.PWQ_PORTAL_DIR?[process.env.PWQ_PORTAL_DIR]:['dist/hybrid','dist/portal']
for(const assets of paths){
    process.env.PWQ_PORTAL_DIR=assets
    for(const browser of [withBrowser,withFirefox]){
        await withPreviews(async (url,demo,password)=>{
            await browser(url,async host=>{
                await login(host,'admin',password)
                await edit(host,browser===withBrowser?'chrome':'firefox')
                await host.visit(url+'?reload=1')
                await saved(host,true)
            })
            await browser(demo,async host=>{
                await login(host,'demo','demo')
                await open(host)
                await check(host,'Colour vision','')
                await set(host,'Colour vision','tritanopia')
                await set(host,'Interface text zoom','120')
                await close(host,'Save')
                await open(host)
                await check(host,'Colour vision','tritanopia')
                await zoom(host,'120','100')
                await close(host,'Cancel')
                await activate(host,'Reset now')
                await host.wait('document.querySelector("[role=dialog]")')
                await activate(host,'Reset now')
                await open(host)
                await check(host,'Colour vision','')
                assert.equal(await host.evaluate('localStorage.getItem("pwq.textZoom")'),null)
                assert.equal(await host.evaluate(`performance.getEntriesByType('resource').some(r=>new URL(r.name).pathname.includes('/api/'))`),false)
            })
            // A fresh profile must recover the account choices, but never the zoom.
            await browser(url,async host=>{
                await login(host,'admin',password)
                await saved(host,false)
            })
        })
        console.log(assets,browser.name,'profile preferences, device zoom and demo isolation passed')
    }
}
