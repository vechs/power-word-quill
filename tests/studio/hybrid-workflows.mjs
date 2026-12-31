// Exercise actual browser forms and controls against temporary data only.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve,withPreviews,activate,fill} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
async function classicFallback(host){
    const href=await host.evaluate('document.querySelector("#pwq-loading a").href')
    const target=new URL(href)
    assert.equal(target.searchParams.get('classic'),'1')
    assert.equal(target.pathname,await host.evaluate('location.pathname'))
    await host.visit(href)
    await host.wait('document.querySelector("#gate #login")')
    assert.equal(await host.evaluate('!!document.querySelector("#pwq-loading")'),false)
}
async function licenses(host){
    const {wait,evaluate}=host
    const path=await evaluate('location.pathname')
    await evaluate('document.querySelector("header button[data-avatar]").click()')
    await activate(host,'Licenses')
    await wait('document.querySelectorAll("[data-license-title]").length>7')
    await fill(host,'Search by project or license','hAnDy')
    await wait('document.querySelectorAll("[data-license-title]").length===1')
    await activate(host,'Handy · MIT')
    await wait('document.querySelector("[data-license-text]")?.textContent.includes("2025 CJ Pais")')
    assert.equal(await evaluate('document.querySelector("[data-license-title]").getAttribute("aria-expanded")'),'true')
    assert(await evaluate('document.querySelector("#pwq-reader").scrollWidth<=innerWidth+1'))
    await activate(host,'Handy · MIT')
    await wait('!document.querySelector("[data-license-text]")')
    await fill(host,'Search by project or license','wasm-bindgen-')
    await wait('document.querySelector("[data-license-title]")?.textContent.startsWith("wasm-bindgen-")')
    await activate(host,'Close')
    await wait('!document.querySelector("[role=dialog]")')
    assert.equal(await evaluate('location.pathname'),path)
}
async function login(host,name,password){
    await host.wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await host.evaluate(`(()=>{
        const f=document.querySelector('#pwq-reader form')
        f.elements.username.value=${JSON.stringify(name)}
        f.elements.password.value=${JSON.stringify(password)}
        f.requestSubmit()
    })()`)
}
const transcript='document.querySelectorAll("#pwq-reader article").length===12'
await serve(null,async demo=>{
    for(const browser of [withBrowser,withFirefox]){
        await browser(demo,async host=>{
            const {evaluate,wait,accessible}=host
            await login(host,'demo','demo')
            await wait(transcript)
            assert.equal(await evaluate('location.pathname'),'/demo/sessions')
            await licenses(host)
            await wait(transcript)
            for(const mode of ['dark','light','contrast','dark']){
                if(await evaluate('document.querySelector("#pwq-reader > div").dataset.theme')!==mode)
                    await evaluate('document.querySelector("[data-theme-cycle]").click()')
                await wait(`document.querySelector("#pwq-reader > div").dataset.theme==='${mode}'`)
                assert(await evaluate('document.querySelector(".sticky").style.background && document.querySelector(".classification").style.color'))
                assert(await evaluate('!!document.querySelector(".search-field[data-glyph] input[type=search]")'))
            }
            if(accessible)assert.deepEqual(await accessible('#pwq-reader article button'),{role:'button',name:'Edit'})
            await evaluate('document.querySelector("article button").focus()')
            await activate(host,'Edit')
            await wait('document.querySelector("[role=dialog] textarea")')
            await activate(host,'Close')
            await wait(transcript)
            assert.equal(await evaluate('document.activeElement.textContent'),'Edit')
            await activate(host,'Review')
            await wait('document.querySelector("[role=dialog]")?.textContent.includes("Unclassified")')
            await activate(host,'Close')
            await activate(host,'Show highlights')
            await wait('document.querySelector("article")?.textContent.includes("Find out who put out the light")')
            await activate(host,'Hide highlights')
            await activate(host,'Session tools')
            for(const tab of ['References','Highlights','Actors','Curate']){
                await activate(host,tab)
                await wait(`document.querySelector(".session-tools h2")?.textContent===${JSON.stringify(tab)}`)
                assert.equal(await evaluate('document.querySelector("#pwq-reader").scrollWidth>innerWidth+1'),false)
                if(tab==='Highlights')await wait('document.querySelector(".tool-highlight")')
            }
            await activate(host,'Session tools')
            await wait('!document.querySelector(".session-tools")')
            await evaluate('document.querySelector(".tag-rail button").click()')
            await wait('document.querySelector(".classification")?.textContent==="In Character"')
            assert.equal(await evaluate('document.querySelectorAll("article.roll .tag-rail").length'),0)
            const filter=value=>evaluate(`(()=>{
                const field=document.querySelector(".session-toolbar input[type=search]")
                field.value=${JSON.stringify(value)}
                field.dispatchEvent(new Event("input",{bubbles:true}))
            })()`)
            await filter('chapter:"The last ferry" speaker:Robin tag:(ic narration) after:2026-10-17')
            await wait('document.querySelectorAll("article").length===2')
            await filter('speaker:@gm')
            await wait('document.querySelector(".session-feed").textContent.includes("does not share")')
            await filter('')
            await wait(transcript)
            await activate(host,'Knowledge')
            await wait('document.querySelectorAll(".journal-comment").length===3')
            await activate(host,'Sources')
            await wait('document.querySelector(".journal-inspector .journal-source")')
            await activate(host,'Discussion')
            await wait('document.querySelector(".journal-reply")')
            await wait('document.querySelector(".journal-article .atlas-window.zoom-1 img")?.naturalWidth > 0')
            await activate(host,'2×')
            await wait('document.querySelector(".journal-article .atlas-window.zoom-2")')
            await activate(host,'Atlas')
            await wait('document.querySelector(".journal-article .atlas-window.zoom-1")')
            await wait('document.querySelector(".atlas-window img")?.naturalWidth > 0')
            await activate(host,'3×')
            await wait('document.querySelector(".atlas-window.zoom-3")')
            assert(await evaluate(`(()=>{
                const map=document.querySelector(".atlas-window")
                return map.scrollWidth>=map.clientWidth*2.9 && document.documentElement.scrollWidth<=innerWidth+1
            })()`))
            await activate(host,'1×')
            await wait('document.querySelector(".atlas-window.zoom-1")')
            await evaluate('document.querySelector(".journal-article .journal-link").click()')
            await wait('document.querySelector(".journal-title")?.textContent==="Mira Vale"')
            const search=value=>evaluate(`(()=>{
                const input=document.querySelector('[data-knowledge-nav] input[type=search]')
                input.focus()
                input.value=${JSON.stringify(value)}
                input.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            await search('The Hollow Beacon')
            await wait('document.querySelector(".journal-title")?.textContent==="The Hollow Beacon"')
            assert(await evaluate('document.activeElement.matches("[data-knowledge-nav] input[type=search]")'))
            await search('')
            await activate(host,'Board')
            await wait('document.querySelector(".lane [data-tile] .category[data-glyph]")')
            await evaluate('history.back()')
            await wait('document.querySelector(".journal-article")')
            await evaluate('history.forward()')
            await wait('document.querySelector(".lanes")')
            assert(await evaluate('!document.querySelector("canvas")'))
            assert.equal(await evaluate('location.pathname'),'/demo/board')
            await host.visit(demo+'/board')
            await wait('document.querySelector(".lanes")')
            await activate(host,'Graph')
            await wait('document.querySelector(".constellation")')
            assert.equal(await evaluate('location.pathname'),'/demo/graph')
            await host.visit(demo+'/graph')
            await wait('document.querySelector(".constellation")')
            await classicFallback(host)
            console.log(browser.name,'login, themes, modal focus, native history and classic fallback passed')
        })
    }
})
if(process.argv.includes('--postgres'))await withPreviews(async(url,_,password)=>{
    await withBrowser(url,async host=>{
        await login(host,'admin',password)
        await activate(host,'New Campaign')
        await fill(host,'Campaign name','Synthetic Harbour')
        await activate(host,'Save')
        await activate(host,'New note')
        await fill(host,'Title','Map room')
        await fill(host,'Text','Start at the old pier.')
        await activate(host,'Save note')
        await host.wait('document.querySelector(".note-page")?.textContent.includes("old pier")')
        await activate(host,'Libraries')
        await activate(host,'New entry')
        await fill(host,'Title','The Lantern')
        await fill(host,'Text','Glass Harbour signals the ferry.')
        await activate(host,'Save')
        await host.wait('!document.querySelector("[role=dialog]") && document.body.innerText.includes("The Lantern")')
    })
    await withBrowser(url,async host=>{
        await login(host,'admin',password)
        await activate(host,'Notebook')
        await host.wait('document.querySelector(".note-page")?.textContent.includes("old pier")')
        await activate(host,'Libraries')
        await host.wait('document.body.innerText.includes("The Lantern")')
        assert(await host.evaluate('!document.querySelector("canvas")'))
        await classicFallback(host)
        await host.wait('!document.querySelector("#library").hidden')
        console.log('Hybrid workspace, campaign, saved knowledge and notebook passed across logins')
    })
})

if(process.argv.includes('--postgres'))await withPreviews(async(root,_,password)=>{
    const prefix='/tools/pwq'
    const base=new URL(prefix,root).href
    for(const browser of [withBrowser,withFirefox])await browser(base+'/preferences',async host=>{
        const {visit,evaluate,wait}=host
        await login(host,'admin',password)
        const page='document.querySelector("main h1")?.textContent==="Preferences"'
        await wait(page)
        assert.equal(await evaluate('location.pathname'),prefix+'/preferences')
        await licenses(host)
        await wait(page)
        assert(await evaluate('!!sessionStorage.getItem("pwq.token/tools/pwq") && !sessionStorage.getItem("pwq.token")'))
        await visit(base+'/preferences')
        await wait(page)
        await activate(host,'Cancel')
        await wait('location.pathname==="/tools/pwq/campaigns"')
        await evaluate('history.back()')
        await wait(page)
        await classicFallback(host)
        await wait('!document.querySelector("#library").hidden')
        await visit(base+'/demo/timeline')
        await login(host,'demo','demo')
        await wait('history.state?.route==="timeline"')
        assert.equal(await evaluate('location.pathname'),prefix+'/demo/timeline')
        await visit(base+'/demo/timeline')
        await wait('history.state?.route==="timeline"')
        console.log(browser.name,'prefixed sign-in, refresh, fallback and nested tour passed')
    })
},{PWQ_BASE_PATH:'/tools/pwq/',PWQ_DEMO:'1'})
