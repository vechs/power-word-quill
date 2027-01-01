// Isolated hybrid portal, real account, ephemeral synthetic campaign. The
// relay and clipboard are local stubs. Never pass an external server URL.
// node tests/studio/vtt-library.mjs [screenshots-directory] [--firefox]
// Omit screenshots when sampling memory. Screenshots resize Chrome only.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {withPreviews,activate} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {browserMemory} from './browser-memory.mjs'

process.env.PWQ_PORTAL_DIR ||= 'dist/hybrid'
const dir=process.argv.slice(2).find(arg=>!arg.startsWith('--'))
if(dir)await mkdir(dir,{recursive:true})

function fixture(){
    const original=window.WebSocket
    const bench=window.vttBench={list:0,read:0,frames:[],revoked:false}
    const pages=['Glass Harbour','The Lantern Guild','The keeper’s ledger','Beacon Hill','Saltmarket',
        'The last ferry','The tide key','The old pier','The fog bell','Harbour records']
    const docs=Array.from({length:300},(_,i)=>({
        kind:'journal',parent:'The Lantern Coast',name:pages[i%10],
        uuid:'JournalEntry.lantern.JournalEntryPage.page'+i
    }))
    const cell=(text,header=false)=>({runs:[{text}],header})
    const blocks=[
        {kind:'heading',level:2,runs:[{text:'The midnight crossing'}]},
        {kind:'paragraph',runs:[{text:'The lamps burn blue ',bold:true},{text:'until the third bell. The last ferry departs from '},
            {text:'the old pier',uuid:docs[7].uuid},{text:'.'}]},
        {kind:'table',rows:[[cell('Watch',true),cell('Signal',true)],[cell('Dusk'),cell('Two lanterns')],[cell('Midnight'),cell('A single bell')]]},
        {kind:'bullet',runs:[{text:'Find the brass key before high tide.'}]},
        {kind:'quote',runs:[{text:'“The light guides more than ships.”',italic:true}]},
    ]
    const pack={id:'world.books',name:'Harbour archives',kind:'journal'}
    const entries=['Logbook','Tide tables'].map((name,i)=>({
        uuid:'Compendium.world.books.JournalEntry.'+i,kind:'journal',name,parent:pack.name
    }))
    const heading={kind:'heading',level:2,runs:[{text:'Same title'}]}
    const paragraph=text=>({kind:'paragraph',runs:[{text}]})
    const gear=[{kind:'actor',name:'Mira',uuid:'Actor.mira'},
        {kind:'scene',name:'East pier',uuid:'Scene.pier',links:['Actor.mira','Page.hidden']},
        ...Array.from({length:13},(_,i)=>({kind:'item',name:'Compass '+(i+1),
            parent:'Mira',uuid:'Actor.mira.Item.i'+i}))]
    bench.packReads=[]
    Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:async()=>{},
        readText:async()=>'PWQ-CHECK '+JSON.stringify({version:'0.2.11',generation:14,protocol:1,
            relay:'https://relay.example',world:'lantern',origin:'https://foundry.example',
            role:'gm',library:true,time:Date.now()})}})
    window.WebSocket=class extends original {
        constructor(url,...args){
            if(new URL(url).hostname!=='relay.example')return super(url,...args)
            if(url!=='wss://relay.example/v2/browser-library')throw Error('Unexpected relay')
            const socket={
                close(){bench.closed=true},
                frame(frame){socket.onmessage({data:JSON.stringify(frame)})},
                send(raw){
                    const q=JSON.parse(raw)
                    if(!q.op)return socket.frame({ready:true,protocol:2,directory:1})
                    if(q.op==='list'){
                        bench.list++
                        return socket.frame({op:'list',docs:bench.revoked?[]:bench.gear?gear:docs,packs:bench.revoked?[]:[pack],truncated:false})
                    }
                    if(q.op==='pack'&&!bench.revoked&&q.pack===pack.id){
                        return socket.frame({op:'pack',pack:pack.id,docs:entries,truncated:false})
                    }
                    if(q.op==='read'&&!bench.revoked&&entries.some(e=>e.uuid===q.uuid)){
                        bench.packReads.push(q.page??0)
                        if(q.uuid===entries[0].uuid)return socket.frame({op:'read',doc:{
                            ...entries[0],text:'Combined fallback',pages:[0,2],
                            blocks:[heading,paragraph('Dawn watch'),heading,paragraph('Night watch')]
                        }})
                        const page=q.page??1
                        return socket.frame({op:'read',doc:{...entries[1],page,pageCount:300,
                            pageName:'Tide '+page,blocks:[paragraph('Weather '+page)]}})
                    }
                    if(q.op!=='read'||bench.revoked)throw Error('Unexpected document read')
                    if(bench.gear){
                        const row=gear.find(x=>x.uuid===q.uuid)
                        if(!row)throw Error('Unknown inventory item')
                        return socket.frame({op:'read',doc:{...row,details:[row.kind==='actor'
                            ?{label:'Armour class',value:'18'}:{label:'Bulk',value:'L'}]}})
                    }
                    if(q.uuid!==docs[bench.read]?.uuid)throw Error('Incorrect page identity')
                    bench.read++
                    socket.frame({op:'read',doc:{...docs.find(d=>d.uuid===q.uuid),blocks}})
                }
            }
            bench.invalidate=()=>socket.frame({op:'invalidate'})
            bench.revoke=()=>{bench.revoked=true;bench.invalidate()}
            queueMicrotask(()=>socket.onopen())
            return socket
        }
    }
    // Observe the first frame after the correct DOM has been committed. This
    // includes frame scheduling but no WebDriver transport in each measurement.
    bench.time=label=>new Promise((resolve,reject)=>{
        const button=[...document.querySelectorAll('button[data-control]')].find(b=>b.textContent===label)
        if(!button)return reject(Error('Missing button '+label))
        const start=performance.now()
        button.click()
        const check=()=>{
            if(performance.now()-start>3000)return reject(Error('Timed out opening '+label))
            const ready=label==='Library'||label==='Refresh library'
                ?document.querySelector('.foundry-entry')
                :document.querySelector('.journal-text')&&document.body.innerText.includes('Page '+bench.read+' of 300')
            if(!ready)return requestAnimationFrame(check)
            requestAnimationFrame(()=>resolve(performance.now()-start))
        }
        requestAnimationFrame(check)
    })
    const sample=now=>{
        if(bench.previous)bench.frames.push(now-bench.previous)
        bench.previous=now
        if(bench.active)requestAnimationFrame(sample)
    }
    bench.begin=()=>{bench.active=true;requestAnimationFrame(sample)}
}
const metrics=(times)=>{
    const ordered=[...times].sort((a,b)=>a-b)
    const at=q=>+ordered[Math.ceil(q*times.length)-1]?.toFixed(2)
    return {n:times.length,p50:at(.5),p95:at(.95),max:at(1)}
}
await withPreviews(async(url,_,password)=>{
    let token
    async function api(path,method='GET',body){
        const r=await fetch(url+'api/v1/'+path,{method,headers:{'content-type':'application/json',
            ...(token?{authorization:'Bearer '+token}:{})},body:JSON.stringify(body)})
        assert.ok(r.ok,'Fixture setup returned '+r.status)
        return r.json()
    }
    token=(await api('login','POST',{username:'admin',password})).token
    const root='workspaces/'+(await api('workspaces'))[0].id+'/campaigns'
    const campaign=(await api(root,'POST',{name:'The Lantern Coast'})).id
    await api(root+'/'+campaign+'/foundry-relay','PUT',{base:0,relay_url:'https://relay.example',world:'lantern',shared:true})
    const browsers=[['chrome',withBrowser]]
    if(process.argv.includes('--firefox'))browsers.push(['firefox',withFirefox])
    for(const [browser,run] of browsers)await run(url,async host=>{
        const {evaluate,wait,visit,call,capture,pid}=host
        const click=label=>activate(host,label)
        const has=s=>'document.body.innerText.includes('+JSON.stringify(s)+')'
        const time=label=>evaluate('vttBench.time('+JSON.stringify(label)+')')
        async function shots(view){
            if(!dir||!call)return
            for(const [size,width,height] of [['mobile',390,844],['browser',1360,850]]){
                await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
                await delay(200)
                if(view==='page'){
                    const [across,stacked]=await evaluate(`(()=>{
                        const nav=document.querySelector('.foundry-navigation').getBoundingClientRect()
                        const article=document.querySelector('.foundry-document').getBoundingClientRect()
                        return [nav.right<=article.left,nav.bottom<=article.top]
                    })()`)
                    assert.equal(across,size==='browser')
                    assert.equal(stacked,size==='mobile')
                }
                if(view==='contents'){
                    await evaluate('document.querySelector(".foundry-contents").scrollIntoView({block:"center"})')
                    await delay(200)
                    assert(await evaluate(`(()=>{
                        const outline=document.querySelector('.foundry-contents')
                        const rect=outline.getBoundingClientRect()
                        return rect.top>=0 && rect.bottom<=innerHeight && outline.scrollWidth<=outline.clientWidth+1
                    })()`),'All ten contents links should fit inside the viewport')
                }
                assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'))
                await capture(dir+'/'+size+'-journal-'+view+'.png')
            }
        }
        await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
        await evaluate(`(()=>{
            const f=document.querySelector('#pwq-reader form')
            f.elements.username.value="admin"
            f.elements.password.value=${JSON.stringify(password)}
            f.requestSubmit()
        })()`)
        await wait(has('The Lantern Coast'))
        await visit(url+'campaign-admin')
        await click('Virtual tabletop')
        await wait(has('Copy player setup'))
        await evaluate('('+fixture.toString()+')()')
        await click('Connect Foundry')
        await wait(has('Install the connector'))
        await click('Register world')
        await wait(has('Copy relay URL'))
        await click('Verify connection')
        await click('Check clipboard')
        await wait(has('Active GM connected'))
        await wait(has('Library enabled in Foundry'))
        await shots('onboarding')
        await click('Return to relay')
        await click('Copy player setup')
        await wait(has('Library'))
        const findPage=async query=>{
            await wait('document.querySelector(".foundry-contents input")')
            await evaluate(`(()=>{
                const input=document.querySelector('.foundry-contents input')
                input.value=${JSON.stringify(query)}
                input.dispatchEvent(new Event('input',{bubbles:true}))
            })()`)
        }
        const before=await browserMemory(pid)
        const listMs=await time('Library')
        assert(await evaluate('!!document.querySelector(".foundry-workspace") && !document.querySelector("[role=dialog]")'))
        const refreshMs=await time('Refresh library')
        await wait(`document.querySelector('.foundry-filter [aria-label="Expand all journals"]')`)
        await click('Expand all journals')
        await wait('document.querySelector(".journal-page")')
        await shots('list')
        await evaluate('vttBench.begin()')
        const pages=[await time('1  Glass Harbour')]
        for(let n=1;n<30;n++)pages.push(await time('Next page'))
        const frames=await evaluate('(vttBench.active=false,vttBench.frames)')
        assert.equal(await evaluate('document.querySelectorAll(".journal-table tr").length'),3)
        assert.equal(await evaluate('vttBench.read'),30)
        assert.equal(await evaluate('vttBench.list'),2)
        await shots('page')
        const opened=await browserMemory(pid)
        const count=()=>evaluate('vttBench.list+vttBench.read')
        const requests=await count()
        await delay(1000)
        const idle=await count()-requests
        assert.equal(idle,0)
        // Inspect the authorised directory locally. A repeated title in this
        // journal must resolve by provider position, not by first title match.
        await click('Table of contents')
        await wait('document.querySelector(".foundry-contents button.foundry-entry:disabled")?.textContent==="30 · Harbour records"')
        assert.equal(await evaluate('document.querySelectorAll(".foundry-contents .foundry-entry").length'),10)
        await shots('contents')
        await findPage('Beacon Hill')
        await wait('document.querySelector(".foundry-contents .foundry-entry")?.textContent==="4 · Beacon Hill"')
        await findPage('31')
        await wait('document.querySelectorAll(".foundry-contents .foundry-entry").length===1')
        assert.equal(await count(),requests)
        await click('31 · Glass Harbour')
        await wait(has('Page 31 of 300'))
        assert.equal(await evaluate('vttBench.read'),31)
        await wait('!document.querySelector(".foundry-contents")')
        await click('Table of contents')
        await wait('document.querySelector(".foundry-contents")')
        // The burst must purge the visible article and queue just one directory read.
        await evaluate('(()=>{vttBench.revoke();vttBench.invalidate();vttBench.invalidate()})()')
        await wait('!document.querySelector(".journal-text")')
        await wait('vttBench.list===3')
        assert(!await evaluate(has('Glass Harbour')))
        assert(!await evaluate('document.querySelector(".foundry-contents")'))
        assert(!await evaluate(has('The midnight crossing')))
        const revoked=await browserMemory(pid)
        assert.equal(await evaluate('vttBench.list'),3)
        assert.equal(await evaluate('document.querySelectorAll(".foundry-entry,.journal-text").length'),0)
        // Restore the synthetic grant, then verify both pack representations.
        await evaluate('(()=>{vttBench.revoked=false;vttBench.invalidate()})()')
        await click('Compendiums')
        await click('journal · Harbour archives')
        await click('journal · Harbour archives · Logbook')
        await wait(has('Dawn watch'))
        assert(!await evaluate(has('Night watch')))
        await click('Table of contents')
        await click('2 · Same title')
        await wait(has('Night watch'))
        assert(await evaluate(has('Page 2 of 2')))
        assert(!await evaluate(has('Dawn watch')))
        await shots('pack')
        await click('Previous page')
        await wait(has('Dawn watch'))
        assert.deepEqual(await evaluate('vttBench.packReads'),[0])
        await click('Back to library')
        await click('journal · Harbour archives · Tide tables')
        await wait(has('Weather 1'))
        await click('Table of contents')
        await findPage('299')
        await wait('document.querySelector(".foundry-contents .foundry-entry")?.textContent==="299"')
        // Unread pages are numbered without probing the relay for their titles.
        assert.deepEqual(await evaluate('vttBench.packReads'),[0,0])
        await click('Table of contents')
        await click('Next page')
        await wait(has('Weather 2'))
        assert(await evaluate(has('Page 2 of 300')))
        assert.deepEqual(await evaluate('vttBench.packReads'),[0,0,2])
        await evaluate(`(()=>{
            const input=document.querySelector('.foundry-jump input')
            input.value='299'
            input.dispatchEvent(new Event('input',{bubbles:true}))
        })()`)
        await click('Go')
        await wait(has('Weather 299'))
        assert.deepEqual(await evaluate('vttBench.packReads'),[0,0,2,299])
        await evaluate('(()=>{vttBench.revoke()})()')
        await wait('!document.querySelector(".journal-text")')
        assert(!await evaluate(has('Weather 299')))
        await wait('vttBench.list===5')
        await evaluate('(()=>{vttBench.revoked=false;vttBench.gear=true;vttBench.invalidate()})()')
        const section = async label => {
            const target=`[...document.querySelectorAll('.foundry-sections button')].find(b=>b.textContent===${JSON.stringify(label)})`
            await wait(target)
            await evaluate(target+'.click()')
            await wait(target+'.getAttribute("aria-pressed")==="true"')
        }
        await section('Items')
        assert(await evaluate(`document.querySelector('.foundry-entry')?.textContent==='item · Mira · Compass 1'`))
        assert(!await evaluate(has('East pier')))
        await shots('categories')
        await section('Actors')
        assert(await evaluate(`document.querySelector('.foundry-entry')?.textContent==='actor · Mira'`))
        assert(!await evaluate(has('Compass 1')))
        assert.equal(await evaluate('vttBench.list'),6)
        await click('actor · Mira')
        await wait(has('Inventory'))
        assert(await evaluate(has('Armour class')))
        assert(!await evaluate(has('Compass 13')))
        await click('Next')
        await click('Compass 13')
        await wait(has('Carried by'))
        assert(await evaluate(has('Bulk')))
        await shots('item')
        await click('Mira')
        await wait(has('Inventory'))
        await click('scene · East pier')
        await wait(has('Related documents'))
        assert(!await evaluate(has('Page.hidden')))
        await click('actor · Mira')
        await wait(has('Inventory'))
        await evaluate('(()=>{vttBench.revoke()})()')
        await wait('vttBench.list===7')
        assert(!await evaluate(has('Mira')))
        await evaluate('document.querySelector(".foundry-top button").click()')
        await wait('vttBench.closed && !document.querySelector(".foundry-workspace")')
        console.log(JSON.stringify({browser,listMs,refreshMs,pagesMs:metrics(pages),framesMs:metrics(frames),idle,
            memoryMiB:{before,opened,revoked}}))
    })
},{PWQ_RELAY_ORIGINS:'https://relay.example'})
