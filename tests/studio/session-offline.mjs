// Disposable browser profiles and temporary PostgreSQL only. Exercise a second
// editor changing the same row while the first is paused, including a reload.
import {withFirefox} from './firefox.mjs'
import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'
import {withBrowser} from './browser.mjs'
import {withPreviews,activate} from './portal-host.mjs'

async function seed(origin,password){
    const base=origin+'api/v1'
    const request=async(path,method='GET',body,token)=>{
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const result=await fetch(base+path,{method,headers,body:JSON.stringify(body)})
        assert(result.ok,path+' '+result.status)
        return result.json()
    }
    const {token}=await request('/login','POST',{username:'admin',password})
    const [workspace]=await request('/workspaces','GET',undefined,token)
    const path='/workspaces/'+workspace.id, campaign=id(), session=id()
    await request(path+'/publish','PUT',{
        campaign_id:campaign,id:session,campaign:'Coast',name:'Beacon',live:false,
        revision:'1',operation_id:id(),base:0,references:[],
        lines:[{id:id(),speaker:'Alex',source:'Microphone',time:'19:00:00',notes:[],
            text:'Two bells.',tag:'ic',actor:'Mara',recording_offset_ms:0}]
    },token)
    const materials=path+'/campaigns/'+campaign+'/materials'
    const tower=id()
    const saveTower=(base,body)=>request(materials+'/'+tower,'PUT',{base,title:'The tower',kind:'note',text:body,visibility:'private'},token)
    await saveTower(0,'Keep watch.')
    const target=path+'/sessions/'+campaign+'/'+session
    return {
        saveTower,
        notes:()=>request(materials,'GET',undefined,token),
        read:()=>request(target+'?view=true','GET',undefined,token),
        edit:(base,line)=>request(target+'/edit','POST',{base,operation_id:id(),changes:[line]},token)
    }
}

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    const {read,edit,notes,saveTower}=await seed(origin,password)
    for(const [browser,width] of [[withBrowser,1440],[withBrowser,390],...(process.argv.includes('--firefox')?[[withFirefox,1280]]:[])])await browser(origin,async host=>{
        const {call,evaluate,wait}=host
        const current=await read()
        const correction='Local correction '+width
        const cloud=async()=>{
            await wait('document.querySelector(".campaign-picker .tool-icon")')
            await evaluate('document.querySelector(".campaign-picker .tool-icon").click()')
        }
        if(browser===withBrowser)await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:width<700})
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector("#pwq-reader form")
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await activate(host,'Sessions')
        await wait('document.querySelector(".line-edit")')
        await wait('document.querySelector(".campaign-picker .tool-icon")?.getAttribute("aria-label")==="Campaign connection · Connected"')
        await cloud()
        await wait('document.body.innerText.includes("Transcript corrections are stored")')
        await host.capture('dist/connection-'+width+'.png')
        await activate(host,'Work offline')
        await wait('document.querySelector(".campaign-picker .offline")')
        assert.equal(await evaluate('document.querySelector(".campaign-picker .offline").title'),'Campaign connection · Sync paused')
        await evaluate('document.querySelector(".line-edit").click()')
        await wait('document.querySelector("textarea")')
        await evaluate(`(()=>{
            const field=document.querySelector("textarea")
            field.value=${JSON.stringify(correction)}
            field.dispatchEvent(new Event("input",{bubbles:true}))
        })()`)
        await activate(host,'Save changes')
        await wait('document.body.innerText.includes("Offline changes")')
        assert.equal((await read()).version,current.version)
        await edit(current.version,{id:current.lines[0].id,text:'Remote '+width,speaker:'Other'})
        await evaluate('location.reload()')
        await wait('performance.getEntriesByType("navigation")[0]?.type==="reload"')
        await wait('document.querySelector(".campaign-picker .offline")')
        if(width===390){
            await host.visit(origin+'campaigns')
            await wait('document.querySelector(".campaign-picker .offline")')
            await activate(host,'Beacon · Offline changes')
            await activate(host,'Resume sync')
            await wait('!document.querySelector(".campaign-picker .offline")')
            await activate(host,'Beacon · Offline changes')
        }else{
            await cloud()
            await activate(host,'Resume sync')
        }
        await activate(host,'Review changes')
        await wait('document.body.innerText.includes("Conflict")')
        await host.capture('dist/conflict-'+width+'.png')
        assert(await evaluate('document.body.innerText.includes('+JSON.stringify(correction)+')'))
        assert(await evaluate(`[...document.querySelectorAll('button')].find(el=>el.textContent==='Save to server').disabled`))
        await evaluate(`(()=>{
            const field=[...document.querySelectorAll('select')].find(el=>el.textContent.includes("Keep draft"))
            field.value='Keep draft'
            field.dispatchEvent(new Event("change",{bubbles:true}))
        })()`)
        await wait(`![...document.querySelectorAll('button')].find(el=>el.textContent==='Save to server').disabled`)
        await activate(host,'Save to server')
        await wait('!document.querySelector("[role=dialog]") && !document.body.innerText.includes("Offline changes") && document.body.innerText.includes('+JSON.stringify(correction)+')')
        const final=await read()
        assert.equal(final.lines[0].speaker,'Other')
        assert.equal(final.lines[0].text,correction)
        await host.visit(origin+'notebook')
        await wait('document.querySelector(".note-result")')
        await cloud()
        await activate(host,'Work offline')
        await activate(host,'The tower')
        await wait('document.querySelector("textarea")')
        await evaluate(`(()=>{
            const field=document.querySelector("textarea")
            field.value='Watch the stairs.'
            field.dispatchEvent(new Event("input",{bubbles:true}))
        })()`)
        await activate(host,'Save text offline')
        await wait('document.body.innerText.includes("Browser draft")')
        await activate(host,'Close')
        await cloud()
        await activate(host,'Resume sync')
        await wait('document.querySelector(".note-result")')
        await evaluate('document.querySelector(".note-result").click()')
        await activate(host,'Edit')
        await activate(host,'Restore text')
        await activate(host,'Confirm')
        await wait('[...document.querySelectorAll("textarea")].some(el=>el.value==="Watch the stairs.")')
        const before=(await notes())[0]
        assert.equal(before.text,'Keep watch.')
        // A separate editor updates the server. Reload removes transient tab
        // state. Recover the saved text explicitly through the campaign picker.
        await saveTower(before.version,'Guard the harbour.')
        await host.visit(origin+'notebook')
        await wait('document.querySelector(".note-result") && !document.querySelector("[role=dialog]")')
        await cloud()
        await wait('document.body.innerText.includes("Browser drafts")')
        await activate(host,'The tower')
        await wait('document.body.innerText.includes("Original") && document.body.innerText.includes("Guard the harbour.")')
        await activate(host,'Use draft · Text')
        await wait(`[...document.querySelectorAll('button')].some(b=>b.textContent==='Stage choices'&&!b.disabled)`)
        await evaluate(`[...document.querySelectorAll('button')].find(b=>b.textContent==='Stage choices').scrollIntoView({block:'end'})`)
        await host.capture('dist/draft-conflict-'+width+'.png')
        await activate(host,'Stage choices')
        await activate(host,'Confirm')
        await wait('[...document.querySelectorAll("textarea")].some(el=>el.value==="Watch the stairs.")')
        const after=(await notes())[0]
        assert.equal(after.text,'Guard the harbour.')
        await saveTower(after.version,'Keep watch.')
        console.log('Offline transcript conflict review and private draft recovery passed',width)
    })
})
