// Exercise publication against a disposable roster, then cancel and verify
// that the original revision and readers still exist. No public endpoints.
import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {mkdir,readFile} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withPreviews,activate} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {seed} from './session-fixture.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await mkdir('dist/review',{recursive:true})
await withPreviews(async(origin,_,password)=>{
    await seed(origin,password,[])
    const api=async(path,method='GET',body,token)=>{
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const res=await fetch(origin+'api/v1'+path,{method,headers,body:JSON.stringify(body)})
        assert.ok(res.ok,path+' '+res.status)
        return res.json()
    }
    const {token}=await api('/login','POST',{username:'admin',password})
    const admin=(path,method,body)=>api(path,method,body,token)
    const [workspace]=await admin('/workspaces')
    const path='/workspaces/'+workspace.id
    const [campaign]=await admin(path+'/campaigns')
    const ids=[]
    for(const username of ['robin','finch','willow']){
        const invite=await admin(path+'/invitations','POST',{role:'player',campaign_id:campaign.id})
        const member=await api('/register','POST',{username,password,...invite})
        const [profile]=await api('/workspaces','GET',undefined,member.token)
        ids.push(profile.user_id)
    }
    const notes=path+'/campaigns/'+campaign.id+'/materials'
    const chart=await readFile('crates/quill_server/web/demo/chart.png','base64')
    const note=randomUUID()
    await admin(notes+'/'+randomUUID(),'PUT',{kind:'knowledge',category:'Location',
        title:'Glass Harbour',base:0,visibility:'campaign',reviewed_cover:true,png:chart,
        text:'@map(25,40) Beacon Hill\n@map(65,74) East pier\n\n| Watch | Assignment |\n| --- | --- |\n| Dawn | Beacon Hill |\n| Dusk | East pier |'})
    await admin(notes+'/'+note,'PUT',{kind:'note',title:'The lighthouse watch',base:0,
        text:'Meet at the east pier before the third bell.',visibility:'selected',recipients:ids.slice(0,2)})
    for(const launch of process.argv.includes('--firefox')?[withBrowser,withFirefox]:[withBrowser]){
        await launch(origin+'notebook',async host=>{
            const {evaluate,wait}=host
            await wait('document.querySelector("form input[autocomplete=current-password]")')
            await evaluate(`(()=>{
                const f=document.querySelector("#pwq-reader form")
                f.elements.username.value="admin"
                f.elements.password.value=${JSON.stringify(password)}
                f.requestSubmit()
            })()`)
            await wait('document.querySelector(".note-result")')
            const engine=host.resize?'firefox':'chrome'
            const resize=async(width,height)=>{
                if(host.resize)await host.resize(width,height)
                else await host.call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
                await wait('innerWidth==='+width)
                await delay(150)
            }
            const shot=async name=>{
                await evaluate('document.fonts.ready.then(()=>true)')
                await delay(250)
                assert.ok(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'))
                await host.capture('dist/review/'+name+'-'+engine+'.png')
            }
            await activate(host,'Knowledge')
            await activate(host,'View image · Glass Harbour')
            await wait('document.querySelector(".atlas-window img")?.naturalWidth>0')
            assert.equal(await evaluate('document.querySelectorAll(".atlas-note").length'),2)
            assert.equal(await evaluate('document.querySelectorAll(".prose-grid th[scope=col]").length'),2)
            assert.equal(await evaluate('document.querySelector(".journal-article").innerText.includes("@map(")'),false)
            await shot('map-table')
            await resize(390,844)
            await shot('map-table-phone')
            await resize(1360,850)
            await activate(host,'Edit')
            await activate(host,'Details, images and links')
            await activate(host,'Map markers')
            await wait('document.querySelector(".atlas-editor img")?.naturalWidth>0')
            await evaluate(`(()=>{
                const map=document.querySelector('.atlas-editor img')
                map.scrollIntoView({block:'center'})
                const box=map.getBoundingClientRect()
                map.dispatchEvent(new MouseEvent("click",{bubbles:true,clientX:box.left+box.width*.65,clientY:box.top+box.height*.35}))
            })()`)
            await wait('document.querySelector(".atlas-editor .atlas-note.cursor")')
            await evaluate(`(()=>{
                const input=document.querySelector('.atlas-editor input:not(.atlas-position)')
                input.value='Ferry landing'
                input.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
            await activate(host,'Place marker')
            await wait('document.querySelector(".atlas-editor").innerText.includes("M3 · Ferry landing")')
            for(const [w,h,suffix] of [[1360,850,''],[390,844,'-phone']]){
                await resize(w,h)
                await evaluate('document.querySelector(".atlas-editor").scrollIntoView({block:"center"})')
                await shot('map-editor'+suffix)
            }
            const remove = '.atlas-editor .marker-row button[aria-label*="M3"]'
            assert(await evaluate('document.querySelector('+JSON.stringify(remove)+')?.title.includes("Ferry landing")'))
            await evaluate('document.querySelector('+JSON.stringify(remove)+').click()')
            await wait('document.querySelectorAll(".atlas-editor .marker-row").length===2')
            await resize(1360,850)
            await activate(host,'Discard draft')
            await wait('!document.querySelector("[role=dialog]")')
            await activate(host,'Graph')
            await activate(host,'Edit links')
            await wait('document.querySelector(".link-choices input")')
            await shot('links')
            await resize(390,844)
            await shot('links-phone')
            await resize(1360,850)
            await activate(host,'Discard draft')
            await wait('!document.querySelector("[role=dialog]")')
            await activate(host,'Notebook')
            await wait('document.querySelector(".note-result")')
            await evaluate(`[...document.querySelectorAll(".note-result")].find(el=>el.textContent.includes("The lighthouse watch")).click()`)
            await activate(host,'Edit')
            for(const username of ['robin','willow']){
                const label=`[...document.querySelectorAll('[role=dialog] label')].find(el=>el.textContent.trim()===${JSON.stringify(username)})`
                await wait(label+'!=null')
                await evaluate(label+'.click()')
            }
            await activate(host,'Save note')
            const dialog='document.querySelector("[role=dialog]")'
            await wait(dialog+'?.innerText.includes("Gain access")')
            const review=await evaluate(dialog+'.innerText')
            assert.match(review,/Gain access\s+willow\s+Lose access\s+robin\s+Keep access\s+finch/)
            assert.ok(!ids.some(id=>review.includes(id)))
            for(const [width,height] of [[1360,850],[390,844]]){
                await resize(width,height)
                await evaluate('document.fonts.ready.then(()=>true)')
                await delay(200)
                assert.ok(await evaluate(`(()=>{
                    const panel=${dialog}
                    return panel.scrollWidth<=panel.clientWidth+1 && document.documentElement.scrollWidth<=innerWidth+1
                        && [...panel.querySelectorAll('button')].every(el=>el.getBoundingClientRect().bottom<=innerHeight+1)
                })()`))
                await host.capture('dist/review/publication-'+(host.resize?'firefox':'chrome')+'-'+width+'.png')
            }
            await activate(host,'Cancel')
            await wait('document.querySelector("[role=dialog] textarea")')
            const item=(await admin(notes)).find(m=>m.id===note)
            assert.equal(item.version,1)
            assert.deepEqual(item.recipients,ids.slice(0,2))
        },launch===withFirefox?{emulateViewport:true}:1)
    }
    console.log('Publication access preview, mobile fit and cancelled revision checks passed.')
})
