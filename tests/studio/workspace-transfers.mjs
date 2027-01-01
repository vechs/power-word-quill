// Transfer a disposable workspace while retaining one campaign as the original GM.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {withPreviews,activate,fill} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR='dist/hybrid'
const targets=[[withBrowser,390]]
if(process.argv.includes('--firefox'))targets.push([withFirefox,1360])
for(const [browser,width] of targets)await withPreviews(async(origin,_,password)=>{
    async function api(token,path,body){
        const headers={'Content-Type':'application/json'}
        if(token)headers.Authorization='Bearer '+token
        const r=await fetch(origin+'api/v1'+path,{method:body?'POST':'GET',headers,body:JSON.stringify(body)})
        assert(r.ok,path+' '+r.status)
        if(r.status!==204)return r.json()
    }
    const owner=(await api(null,'/login',{username:'admin',password})).token
    const source=(await api(owner,'/workspaces'))[0].id
    const root='/workspaces/'+source
    const keep='The Silent Beacon',give='The Shifting Hills',name='West Watch'
    for(const title of [keep,give])await api(owner,root+'/campaigns',{name:title})
    const invite=await api(owner,root+'/invitations',{role:'editor'})
    const player=await api(null,'/register',{...invite,username:'river',password})
    await browser(origin+'workspace-admin',async host=>{
        const {call,evaluate,wait,capture}=host
        if(browser===withBrowser)await call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:true})
        await wait('document.querySelector("form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector("#pwq-reader form")
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await activate(host,'Members')
        await activate(host,'Transfer ownership')
        const check='[...document.querySelectorAll("[role=dialog] label")].find(l=>l.textContent.includes('+JSON.stringify(keep)+'))?.querySelector("input[type=checkbox]")'
        await wait(check)
        assert.equal(await evaluate('document.querySelectorAll("[role=dialog] input[type=checkbox]:checked").length'),0)
        await evaluate(check+'.click()')
        await fill(host,'Workspace name',name)
        await fill(host,'Type TRANSFER to confirm','TRANSFER')
        assert(await evaluate('document.querySelector("[role=dialog]").scrollWidth <= innerWidth+1'))
        await capture('dist/workspace-transfer-'+width+'.png')
        await activate(host,'Transfer workspace')
        await wait('!document.querySelector("[role=dialog]")')
        const spaces=await api(owner,'/workspaces')
        assert.equal(spaces.find(s=>s.id===source)?.role,'editor')
        const destination=spaces.find(s=>s.name===name)
        assert.equal(destination?.role,'owner')
        assert.deepEqual((await api(owner,'/workspaces/'+destination.id+'/campaigns')).map(c=>c.name),[keep])
        assert.equal((await api(player.token,'/workspaces')).find(s=>s.id===source)?.role,'owner')
        assert.deepEqual((await api(player.token,root+'/campaigns')).map(c=>c.name),[give])
    })
})
