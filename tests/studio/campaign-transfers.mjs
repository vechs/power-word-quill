// A transferred campaign must be reachable without an active campaign or workspace.
import assert from 'node:assert/strict'
import {randomUUID as id} from 'node:crypto'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {withPreviews,activate,fill} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
await withPreviews(async(origin,_,password)=>{
    async function api(token,path,body,method=body?'POST':'GET'){
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const r=await fetch(origin+'api/v1'+path,{method,headers,body:JSON.stringify(body)})
        assert(r.ok,path+' '+r.status)
        if(r.status!==204)return r.json()
    }
    const owner=(await api(null,'/login',{username:'admin',password})).token
    const source='/workspaces/'+(await api(owner,'/workspaces'))[0].id
    const targets=[[withBrowser,'quill',390]]
    if(process.argv.includes('--firefox'))targets.push([withFirefox,'river',1280])
    for (const [browser,username,width] of targets){
        const campaign=id()
        const title=width>700?'The Quiet Harbour':'The Shifting Hills'
        await api(owner,source+'/publish',{campaign_id:campaign,id:id(),campaign:title,name:'Beacon',
            live:false,revision:'1',operation_id:id(),base:0,references:[],lines:[]},'PUT')
        const invite=await api(owner,source+'/invitations',{role:'viewer',campaign_id:campaign})
        const player=await api(null,'/register',{...invite,username,password})
        const name='West Watch'
        if(width>700)await api(player.token,'/workspaces',{name})
        await api(owner,source+'/campaigns/'+campaign+'/leave',{action:'transfer',successor:player.user_id})
        assert.equal((await api(player.token,'/campaign-transfers')).length,1)
        await browser(width<700 ? origin+"campaign-transfers" : origin,async host=>{
            const {call,evaluate,wait,capture}=host
            if(browser===withBrowser)await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:true})
            await wait('document.querySelector("form input[autocomplete=current-password]")')
            await evaluate(`(()=>{
                const f=document.querySelector("#pwq-reader form")
                f.elements.username.value=${JSON.stringify(username)}
                f.elements.password.value=${JSON.stringify(password)}
                f.requestSubmit()
            })()`)
            const avatar='document.querySelector("#pwq-reader .avatar.transfers-pending")'
            if(width>=700){
                await wait(avatar)
                await evaluate(avatar+'.click()')
                await activate(host,'Campaign transfers · 1')
            }
            await wait('document.querySelector("[role=dialog]")?.textContent.includes("Review transfer")')
            await capture('dist/campaign-inbox-'+width+'.png')
            await activate(host,'Review transfer')
            const selector='document.querySelector("[role=dialog] select")'
            await wait(selector)
            const labels=await evaluate(`[...${selector}.options].map(o=>o.textContent)`)
            if(width>700){
                assert.deepEqual(labels,['Choose a workspace',name,'Create a new workspace'])
                await evaluate(`(()=>{const s=${selector};s.selectedIndex=1;s.dispatchEvent(new Event("change",{bubbles:true}))})()`)
            }else{
                assert.deepEqual(labels,['Choose a workspace','Create a new workspace'])
                await fill(host,'Workspace name',name)
            }
            await wait('!document.querySelector("[role=dialog] button:disabled")')
            await capture('dist/campaign-accept-'+width+'.png')
            await activate(host,'Accept transfer')
            await wait('!document.querySelector("[role=dialog]")')
            await wait(`document.querySelector('.campaign-picker .campaign-name')?.textContent===${JSON.stringify(title)}`)
            assert.equal((await api(player.token,'/campaign-transfers')).length,0)
            assert.equal((await api(owner,'/campaign-transfers')).length,0)
            assert((await api(player.token,'/workspaces')).some(s=>s.name===name&&s.role==='owner'))
        })
    }
})
