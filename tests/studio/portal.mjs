// Exercise the actual WASM canvas at the 1360x850 reference viewport. The
// underlying controllers are only witnesses, never the source of the actions.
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

async function canvas({click,call,wait}) {
    await wait('document.querySelector("#pwq-loading")?.hidden && document.querySelector("canvas")?.width')
    await delay(350)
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
        await wait('!document.querySelector("#popup").open')
    }
    return {press,type,save}
}

await serve(null, url => withBrowser(url, async browser => {
    const {press,type,save} = await canvas(browser)
    const {evaluate,call,wait,visit} = browser
    await type(800,297,'demo')
    await type(800,370,'demo')
    await press(800,415)
    await wait('!document.querySelector("#library").hidden')
    await press(230,286)
    await wait('document.querySelector("#popup").open')
    for (const type of ['keyDown','keyUp'])
        await call('Input.dispatchKeyEvent',{type,key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    await wait('!document.querySelector("#popup").open')
    await delay(200)
    await press(544,100)
    await wait('document.querySelectorAll(".neighbour").length === 8')
    await press(355,101)
    await press(770,103)
    await type(600,255,'The crossing')
    await type(540,395,'Meet at the old bridge before dawn.')
    await save(600,789)
    await wait('document.querySelector(".note-page")?.textContent.includes("before dawn")')
    await visit(url+'?revisit=1#pwq-demo')
    await canvas(browser)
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
        await browser.wait('!document.querySelector("#library").hidden')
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
                const saved = 'document.querySelector(".note-page")?.textContent.includes("old pier")'
                await withBrowser(url, async browser => {
                    const {press,type,save} = await login(browser)
                    await press(651,139)
                    await type(550,432,'Synthetic Harbour')
                    await press(600,478)
                    await delay(400)
                    await press(74,101)
                    await browser.wait('document.querySelector(".notebook-screen.show-campaigns")')
                    await press(926,101)
                    await type(436,276,'Map room')
                    await type(440,408,'Start at the old pier.')
                    await save(628,783)
                    await browser.wait(saved)
                })
                await withBrowser(url, async browser => {
                    const {press} = await login(browser)
                    await press(410,100)
                    await browser.wait(saved)
                })
                console.log('GPUI server login, campaign creation and note persistence passed')
            })
        } finally {
            pg('pg_ctl','-D',data,'-w','stop')
        }
    } finally {
        await rm(dir,{recursive:true,force:true})
    }
}
