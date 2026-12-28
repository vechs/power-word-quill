// Exercise the actual WASM canvas at the 1360x850 reference viewport. Check
// canvas changes and persisted effects independently of the renderer.
import assert from 'node:assert/strict'
import {spawn, execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {once} from 'node:events'
import {mkdtemp, rm} from 'node:fs/promises'
import {join} from 'node:path'
import {createInterface} from 'node:readline'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'

async function serve(config, run) {
    const env = {PATH:process.env.PATH, PWQ_PORTAL_DIR:process.env.PWQ_PORTAL_DIR || 'dist/portal',
        PWQ_LISTEN:'127.0.0.1:0', ...config}
    const child = spawn(process.env.PWQ_SERVER || 'target/server/debug/quill_server',
        config ? [] : ['--demo-only'], {env,stdio:['ignore','pipe','inherit']})
    const exit = once(child,'exit')
    try {
        const lines = createInterface({input:child.stdout})
        const [line] = await Promise.race([once(lines,'line'),exit.then(()=>[''])])
        assert.match(line,/127\.0\.0\.1:\d+$/)
        await run('http://' + line.split(' ').at(-1) + (config ? '/' : '/demo'))
    } finally {
        child.kill()
        await exit
    }
}

async function canvas({click,call,wait,evaluate}) {
    await wait('document.querySelector("#pwq-loading")?.hidden && document.querySelector("canvas")?.width')
    await delay(450)
    assert.equal(await evaluate('document.querySelector("#pwq-controller,form,dialog,#library") === null'),true)
    assert.equal(await evaluate('performance.getEntriesByType("resource").some(r=>/\\/(app|portal-controller)\\.js$/.test(r.name))'),false)
    const press = async (x,y) => { await click(x,y); await delay(160) }
    const type = async (x,y,text) => {
        await press(x,y)
        await call('Input.insertText',{text})
        await delay(150)
    }
    const save = async (x,y) => {
        await call('Input.dispatchMouseEvent',{type:'mouseWheel',x:650,y:534,deltaX:0,deltaY:1170})
        await delay(400)
        await press(x,y)
        await delay(350)
    }
    return {press,type,save}
}

await serve(null, url => withBrowser(url, async browser => {
    const {press,type,save} = await canvas(browser)
    const {evaluate,call,wait,visit} = browser
    await type(800,297,'demo')
    await type(800,370,'demo')
    await press(800,415)
    const sample = 'JSON.parse(sessionStorage.getItem("pwq.lantern-demo.v1"))?.data'
    await wait(sample+'.lines.length > 0')
    const frame = async () => (await call("Page.captureScreenshot",{clip:{x:10,y:150,width:1200,height:600,scale:1}})).data
    const transcript = await frame()
    await press(230,286)
    assert.ok(await frame() !== transcript,'editing changes the canvas')
    for (const type of ['keyDown','keyUp'])
        await call('Input.dispatchKeyEvent',{type,key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    await delay(200)
    assert.ok(await frame() === transcript,'Escape returns to the transcript')
    await press(544,100)
    assert.ok(await frame() !== transcript,'graph rendered')
    await press(355,101)
    await press(770,103)
    await type(600,225,'The crossing')
    await type(540,335,'Meet at the old bridge before dawn.')
    await save(600,789)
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
        await ui.type(550,300,'admin')
        await ui.type(560,372,password)
        await ui.press(540,511)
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
                    const {press,type,save} = await login(browser)
                    await press(651,139)
                    await type(550,432,'Synthetic Harbour')
                    await press(600,478)
                    await delay(400)
                    await press(74,101)
                    await delay(240)
                    await press(926,101)
                    await type(436,276,'Map room')
                    await type(440,408,'Start at the old pier.')
                    await save(628,720)
                    await persisted(browser,saved)
                    await press(1035,30)
                    await delay(320)
                    await press(158,158)
                    await type(555,328,'The Lantern')
                    await type(484,530,'Glass Harbour signals the ferry.')
                    await press(678,585)
                    await persisted(browser,library)
                })
                await withBrowser(url, async browser => {
                    const {press} = await login(browser)
                    await press(410,100)
                    await persisted(browser,saved)
                    await persisted(browser,library)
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
