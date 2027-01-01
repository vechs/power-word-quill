// Exercise the actual WASM canvas at the 1360x850 reference viewport. Check
// canvas changes and persisted effects independently of the renderer.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {mkdtemp, rm} from 'node:fs/promises'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'

import {activate,clickNavigation,serve,fill} from './portal-host.mjs'

async function signIn({wait,evaluate},username,password){
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const form=document.querySelector("#pwq-reader form")
        form.elements.username.value=${JSON.stringify(username)}
        form.elements.password.value=${JSON.stringify(password)}
        form.requestSubmit()
    })()`)
}

async function canvas({click,call,wait,evaluate}) {
    await wait('document.querySelector("#pwq-loading")?.hidden && (document.querySelector("canvas")?.width || document.querySelector("#pwq-reader form"))')
    await delay(450)
    assert.equal(await evaluate('document.querySelector("#pwq-controller,#library") === null'),true)
    assert.equal(await evaluate('performance.getEntriesByType("resource").some(r=>/\\/(app|portal-controller)\\.js$/.test(r.name))'),false)
    const press = async (x,y) => { await click(x,y); await delay(160) }
    const type = async (x,y,text) => {
        await press(x,y)
        await call('Input.insertText',{text})
        await delay(150)
    }
    return {press,type}
}

await serve(null, url => withBrowser(url, async browser => {
    const {press,type} = await canvas(browser)
    const {evaluate,call,wait,visit} = browser
    await signIn(browser,'demo','demo')
    const sample = 'JSON.parse(sessionStorage.getItem("pwq.lantern-demo.v1"))?.data'
    await wait(sample+'.lines.length > 0 && document.querySelector("canvas article")')
    await delay(500)
    const frame = async () => (await call("Page.captureScreenshot",{clip:{x:10,y:150,width:1200,height:600,scale:1}})).data
    const transcript = await frame()
    // The shared campaign bar changes height with the theme and type metrics.
    // Keep the physical click relative to the GPUI workspace below it.
    const top = await evaluate('document.querySelector("#pwq-navigation").getBoundingClientRect().bottom')
    await press(1221, top + 172) // First speech row's edit pencil at 1360px.
    await wait('document.querySelector("canvas [role=dialog]")')
    assert.ok(await frame() !== transcript,'editing changes the canvas')
    for (const type of ['keyDown','keyUp'])
        await call('Input.dispatchKeyEvent',{type,key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    await delay(200)
    assert.ok(await frame() === transcript,'Escape returns to the transcript')
    await clickNavigation(browser,'Knowledge')
    await clickNavigation(browser,'Graph')
    await wait('document.querySelector(`canvas select[aria-label="Centre graph on entry"]`)')
    assert.ok(await frame() !== transcript,'graph rendered')
    await clickNavigation(browser,'Notebook')
    await clickNavigation(browser,'New note')
    await delay(350)
    await type(600,246,'The crossing')
    await type(540,561,'Meet at the old bridge before dawn.')
    await press(600,297)
    await wait(sample+'.items[0].text.includes("before dawn")')
    await visit(url+'?revisit=1#pwq-demo')
    await canvas(browser)
    assert.equal(await evaluate(sample+'.items[0].title'),'The crossing')
    assert.equal(await evaluate('performance.getEntriesByType("resource").some(r=>r.name.includes("/api/"))'),false)
    assert.equal(await evaluate('performance.getEntriesByType("resource").find(r=>r.name.endsWith(".wasm"))?.transferSize'),0)
    await visit(url+'?classic=1')
    await wait('document.querySelector("#gate") && !document.getElementById("pwq-controller")')
    console.log('GPUI demo, editor, graph, note, WASM cache and classic fallback passed')
}))

// Never connect to an existing installation. Only this temporary cluster is
// trusted, bound to a private Unix socket with no TCP listener.
if (process.argv.includes('--postgres')) {
    const dir = await mkdtemp('/tmp/pwq-portal-')
    const data = join(dir,'pg')
    const pg = (cmd,...args) => execFileSync(cmd,args,{stdio:'inherit',env:{PATH:process.env.PATH,LC_ALL:'C'}})
    const password = randomUUID()
    const login = async browser => {
        const ui = await canvas(browser)
        await signIn(browser,'admin',password)
        await browser.wait('!!sessionStorage.getItem("pwq.token")')
        await delay(400)
        return ui
    }
    try {
        pg('initdb','-D',data,'-A','trust','-U','portal','-E','UTF8','--no-sync')
        pg('pg_ctl','-D',data,'-l',join(dir,'log'),'-o',"-h '' -k "+dir+' -p 55333','-w','start')
        try {
            await serve({PWQ_ADMIN_PASSWORD:password,PWQ_REQUIRE_INVITATION:'false',
                PWQ_DATABASE_URL:'postgresql://portal@localhost:55333/postgres?host='+dir,
                PWQ_MEDIA_DIR:join(dir,'media')}, async url => {
                const persisted = async (browser, query) => {
                    for(let i=0;i<12;i++) {
                        if(await browser.evaluate(query))return
                        await delay(250)
                    }
                    assert.fail("Expected the reviewed change in the isolated database")
                }
                const library = `(async()=>{
                    const response=await fetch('/api/v1/collections',{headers:{Authorization:'Bearer '+sessionStorage.getItem('pwq.token')}})
                    return response.ok && (await response.json()).pages.some(page=>page.title==='The Lantern' &&
                        page.text==='Glass Harbour signals the ferry.' && page.own && page.access==='private')
                })()`
                const saved = `(async()=>{
                    const resource = performance.getEntriesByType('resource').find(r=>r.name.endsWith('/materials'))
                    if(!resource)return false
                    const response=await fetch(resource.name,{headers:{Authorization:'Bearer '+sessionStorage.getItem('pwq.token')}})
                    return response.ok && (await response.json()).some(item=>item.title==='Map room' && item.text.includes('old pier'))
                })()`
                await withBrowser(url, async browser => {
                    await login(browser)
                    // Exercise the actual accessible reading view as well as
                    // pointer input in the demo canvas above.
                    await browser.evaluate('document.querySelector("#pwq-switch").click()')
                    await browser.wait('document.querySelector("#pwq-reader main")')
                    await activate(browser,'New Campaign')
                    await fill(browser,'Campaign name','Synthetic Harbour')
                    await activate(browser,'Save')
                    await activate(browser,'New note')
                    await fill(browser,'Title','Map room')
                    await fill(browser,'Text','Start at the old pier.')
                    await activate(browser,'Save note')
                    await persisted(browser,saved)
                    await activate(browser,'Libraries')
                    await activate(browser,'New entry')
                    await fill(browser,'Title','The Lantern')
                    await fill(browser,'Text','Glass Harbour signals the ferry.')
                    await activate(browser,'Save')
                    await persisted(browser,library)
                })
                await withBrowser(url, async browser => {
                    await login(browser)
                    await clickNavigation(browser,'Notebook')
                    await persisted(browser,saved)
                    await persisted(browser,library)
                    // Both web shells share the compact menu. Check the full
                    // canvas host on the same campaign across both breakpoints.
                    const resize=(width,height)=>browser.call('Emulation.setDeviceMetricsOverride',{
                        width,height,mobile:width<700,deviceScaleFactor:1
                    })
                    await resize(390,844)
                    await activate(browser,'Menu')
                    await browser.wait('document.querySelector("canvas [role=dialog]")')
                    await activate(browser,'Libraries')
                    await browser.wait('!document.querySelector("canvas [role=dialog]")')
                    await resize(1360,850)
                    await browser.wait(`[...document.querySelectorAll("canvas .transfer-scopes button")].some(b=>b.textContent==="My knowledge")`)
                    assert(!await browser.evaluate(`[...document.querySelectorAll("canvas header button")].some(b=>b.textContent==="Libraries")`))
                    assert.equal(await browser.evaluate('performance.getEntriesByName("pwq-wasm-ready").length'),1)
                })
                console.log('GPUI server login, campaign creation, private knowledge and note persistence passed')
            })
        } finally {
            pg('pg_ctl','-D',data,'-w','stop')
        }
    } finally {
        await rm(dir,{recursive:true,force:true})
    }
}
