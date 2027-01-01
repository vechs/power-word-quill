import {createHash as noticeHash} from 'node:crypto'
// Full product surfaces and PostgreSQL. Only the disposable synthetic owner is used.
import {withPreviews,activate,fill as fillDialog} from './portal-host.mjs'
import {withFirefox} from './firefox.mjs'
import {withBrowser} from './browser.mjs'
import {mkdir,mkdtemp,rm,writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
process.env.PWQ_PORTAL_DIR='dist/hybrid'
const dest=process.argv.slice(2).find(arg=>!arg.startsWith('--'))
if(dest) await mkdir(dest,{recursive:true})
const browser = (process.env.PWQ_TEST_FIREFOX || process.argv.includes('--firefox'))
    ? (url,run)=>withFirefox(url,run,{emulateViewport:true}) : withBrowser
const prefix=process.env.PWQ_TEST_PREFIX || ''
// One full page and one distinct second-page creation. Never read an
// operator's cache or import real game data into screenshots.
const templateTitle='Windwatch Guardian'
const templateProse='The guardian signals lost ships with [[Flare|Spell]].'
const templateCopy='Breakwater Sentinel'
const policyCatalogue=process.env.PWQ_TEST_POLICY==='1'
function syntheticIndex(){
    const entries=Array.from({length:21},(_,index)=>{
        const title=index===20 ? templateTitle : 'Beacon guard '+(index+1)
        const draft={
            system:'pf2e',kind:'monster',name:title,description:'',
            level:3,hp:48,ac:19,speed:25,fortitude:10,reflex:8,will:7,perception:9,
            strike:'Claw',attack:12,damage:'1d8+5',damage_type:'slashing',
            traits:['elemental'],languages:['common'],skills:[{name:'stealth',modifier:8}],
            actions:[{name:'Harbour cry',cost:1,description:''},{name:'Gale',cost:2,description:''}],
            passives:[{name:'Wind sense',description:'Feel incoming squalls.'}]
        }
        if(policyCatalogue)delete draft.passives
        if(index===20){
            if(!policyCatalogue)draft.description=templateProse
            draft.spellcasting=[{name:'Beacon magic',mode:'prepared',tradition:'primal',dc:18,attack:8,
                slots:[0,2,1],spells:[{name:'Flare',rank:1,uses:2},{name:'Swell',rank:2,uses:1}]}]
        }
        return {title,kind:'monster',pack:'pf2e.coast',publication:index===20?'Coastal Creatures':'Tales of the Old Pier',remaster:index===20,draft}
    })
    const sources={}
    const body='TX 9-307-067 Attribution Notice Reserved Material'
    const notice_id=noticeHash('sha256').update(body).digest('hex')
    for(const row of entries){
        const id=(row.remaster?'a':'b').repeat(64)
        Object.assign(row,{source:id,license:'ORC'})
        sources[id]={id,system:'pf2e',revision:'synthetic',license:'ORC',publication:row.publication,...(policyCatalogue?{notice_id}:{notice:body}),ai:false,export:true}
    }
    if(!policyCatalogue)return {format:6,projection:'reviewed-content-v1',system:'pf2e',revision:'synthetic',sources,entries}
    return {format:7,projection:'policy-mechanics-v1',notices:{[notice_id]:body},system:'pf2e',revision:'synthetic',sources,entries}
}

async function exercise(origin,_,password,replica){
    const base=root=>root+(prefix ? prefix.slice(1)+'/' : '')
    const url=base(origin)
    const binding=await browser(url,host=>exerciseWorkspace(host,url,password))
    await replica({PWQ_WIZARD_BINDINGS:JSON.stringify([binding])},async second=>{
        const paired=base(second)
        await browser(paired,host=>exerciseWorkspace(host,paired,password,true))
    })
}

// Configure a review destination without connecting or submitting any proposal.
async function enableReview(url,password){
    let token
    async function api(path,method='GET',body){
        const response=await fetch(url+'api/v1/'+path,{method,headers:{
            'content-type':'application/json',...(token?{authorization:'Bearer '+token}:{})
        },body:JSON.stringify(body)})
        assert.ok(response.ok,'Synthetic relay setup returned '+response.status)
        return response.json()
    }
    token=(await api('login','POST',{username:'admin',password})).token
    const workspace=(await api('workspaces'))[0].id
    const root='workspaces/'+workspace+'/campaigns'
    const [{id}]=await api(root)
    const preset={relay_url:'https://relay.example',world:'lantern'}
    await api(root+'/'+id+'/foundry-relay','PUT',{base:0,...preset,shared:true})
    return {...preset,workspace,campaign:id,secret:'a'.repeat(64)}
}

// Only replace the synthetic relay. The real server freshly signs each
// operation and checks the destination again before showing its result.
function installCatalogue(){
    const Socket=window.WebSocket
    window.WebSocket=class {
        constructor(url,...args){
            if(url!=='wss://relay.example/v2/browser-catalogue')return new Socket(url,...args)
            queueMicrotask(()=>this.onopen?.())
        }
        close(){}
        send(data){
            const msg=JSON.parse(data)
            if(!this.authorised){
                if(msg.world!=='lantern'||!/^[a-f0-9]{64}$/.test(msg.proof))throw Error()
                this.authorised=true
                return
            }
            const lease='00112233-4455-6677-8899-aabbccddeeff'
            if(msg.op==='open')this.answer({lease,count:3})
            else if(msg.op==='search' && msg.lease===lease)this.answer({page:0,more:false,templates:[
                {title:'Tidal Griffin',kind:'monster',publication:'Harbour Legends',pack:'Coastal Creatures',version:1,handle:0}
            ]})
            else if(msg.op==='close' && msg.lease===lease)this.answer({closed:true})
            else throw Error()
        }
        answer(value){queueMicrotask(()=>this.onmessage?.({data:JSON.stringify(value)}))}
    }
}

async function exerciseWorkspace(host,url,password,paired=false){
    const {evaluate,wait,call,capture}=host
    const has=text=>'document.body.innerText.includes('+JSON.stringify(text)+')'
    const click=label=>activate(host,label)
    // Locate by visible field caption within the active workspace. Component
    // editors can repeat the same caption so fill the last matching row.
    async function fill(label,value){
        const target=`[...document.querySelectorAll('.wizard-workspace label')].filter(l=>l.querySelector('span')?.textContent===${JSON.stringify(label)}).at(-1)?.querySelector('input,textarea,select')`
        await wait(target)
        await evaluate(`(()=>{
            const el=${target}
            el.focus()
            el.value=${JSON.stringify(String(value))}
            el.dispatchEvent(new Event(el.matches('select')?'change':'input',{bubbles:true}))
        })()`)
    }
    async function checkWorkspace(){
        await wait('document.querySelector(".wizard-workspace .wizard-header h2")')
        assert.equal(await evaluate('location.href'),url+'wizard')
        assert.equal(await evaluate('!!document.querySelector("[role=dialog], [aria-modal=true]")'),false)
        assert.equal(await evaluate('!!document.querySelector(".wizard-workspace").closest("[inert]")'),false)
    }
    async function shots(name){
        for(const [view,width,height] of [['mobile',390,844],['browser',1360,850]]){
            if(host.resize)await host.resize(width,height)
            else await call('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<500,deviceScaleFactor:1})
            await delay(200)
            const focus={strikes:'Attack name',casting:'Casting entry','monster-automation':'Applies to'}[name]
            if(focus){
                await evaluate(`[...document.querySelectorAll('.wizard-workspace label')].find(el=>el.querySelector('span')?.textContent===${JSON.stringify(focus)}).scrollIntoView({block:'center'})`)
                await delay(100)
            }
            if(name==='template-spells'){
                await evaluate(`[...document.querySelectorAll('.wizard-review h3')].find(el=>el.textContent==='Spellcasting').scrollIntoView({block:'center'})`)
                await delay(100)
            }
            if(['remaster','bestiary'].includes(name))await evaluate('document.querySelector(".wizard-header").scrollIntoView()')
            assert.equal(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'),true)
            if(name!=='role'){
                await checkWorkspace()
                assert.equal(await evaluate(`[...document.querySelectorAll('#pwq-reader, .wizard-workspace, .wizard-panel, .wizard-grid, .wizard-template-pick')].every(e=>e.scrollWidth<=e.clientWidth+1)`),true,view+' '+name)
            }
            if(dest)await capture(dest+'/'+view+'-'+name+'.png')
        }
    }
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const f=document.querySelector('#pwq-reader form')
        f.elements.username.value="admin"
        f.elements.password.value=${JSON.stringify(password)}
        f.requestSubmit()
    })()`)
    if(paired){
        await wait(has('The Lantern Coast'))
        await host.visit(url+'wizard')
        await wait(has('Open Foundry catalogue'))
        await evaluate('('+installCatalogue.toString()+')()')
        await click('Open Foundry catalogue')
        await wait(has('Foundry · 3 sources'))
        assert.equal(await evaluate(has('Pairing code')),false)
        await click('Browse templates')
        await click('Search packs')
        await wait(has('Tidal Griffin'))
        await shots('shared-compendiums')
        await click('Disconnect catalogue')
        await wait(has('Open Foundry catalogue'))
        assert.equal(await evaluate(has('Tidal Griffin')),false)
        return
    }
    await click('New Campaign')
    await fillDialog(host,'Campaign name','The Lantern Coast')
    await click('Save')
    await wait(has('New note'))
    await host.visit(url+'campaign-admin')
    await wait(has('Become a GM'))
    await click('Campaign wizard')
    await checkWorkspace()
    await wait(has('Set game system'))
    assert.equal(await evaluate(has('MCP access')),false)
    await shots('owner')
    await host.visit(url+'campaign-admin')
    await click('Become a GM')
    await wait(has('This change appears'))
    await shots('role')
    await evaluate('[...document.querySelectorAll("[role=dialog] button")].find(b=>b.textContent==="Become a GM").click()')
    await wait(has('Step down as GM'))
    const binding=await enableReview(url,password)
    await click('Campaign wizard')
    await checkWorkspace()
    await click('Set game system')
    await click('Encounter')
    await fill('Name','Ambush on Beacon Hill')
    await fill('Creature','Lantern Warden')
    await fill('Description','The beacon flares. The warden blocks the harbour steps.')
    await shots('encounter')
    await click('Check balance')
    await wait(has('40 XP · Trivial'))
    await wait(has('Suggested treasure'))
    await shots('balance')
    await click('Moderate · 80 XP · Group 1 × 2')
    await click('Check balance')
    await wait(has('80 XP · Moderate'))
    await click('Add to description')
    await wait(`[...document.querySelectorAll('.wizard-workspace label')].some(l=>
        l.querySelector('span')?.textContent==='Description' &&
        l.querySelector('input,textarea')?.value.includes('harbour steps.\\n\\nLoot · '))`)
    await click('Save and evaluate')
    await wait(has('80 XP · Moderate'))
    await wait(has('Ambush on Beacon Hill'))
    await wait(has('Scenes and Journals → PWQ Exports'))
    await wait(has('unstarted combat'))
    await shots('drafts')
    await click('Review for Foundry')
    await wait(has('Foundry destination'))
    await wait(has('hidden combatants'))
    await wait(has('Send for GM approval'))
    await shots('foundry-review')
    await click('Back to library')
    await click('Monster')
    await fill('Name','Tidewatch Sentinel')
    await fill('Collection','Coast/Guardians')
    await click('Add primary strike')
    for(const [label,value] of Object.entries({
        Level:3,'Hit points':48,'Armour class':19,Fortitude:10,Reflex:8,Will:7,
        Perception:9,Attack:12,'Damage dice':'1d8+5',Adjustment:'elite'
    })) await fill(label,value)
    await fill('Attack traits (comma-separated)','agile, magical')
    await click('Add damage component')
    await fill('Additional damage','1d4')
    await fill('Damage type','bleed')
    await fill('Category','persistent')
    await click('Additional attacks · 0')
    await click('Add custom')
    await fill('Attack name','Beacon ray')
    await fill('Maximum range (ft)',60)
    await fill('Damage dice','2d6')
    await fill('Damage type','spirit')
    await fill('Only when','In fog')
    await shots('strikes')
    await click('Spellcasting · 0')
    await click('Add custom')
    await fill('Casting entry','Tide magic')
    await fill('Tradition','primal')
    await fill('Slots by rank (0–10)','0,2,1')
    await click('Add spell')
    await fill('Spell name','Sea light')
    await fill('Uses','2')
    await shots('casting')
    await click('Actions · 0')
    let totalActions=0
    for(const [cost,name,description] of [
        ['reaction','Catch the line','When a sailor falls, pull them back aboard.'],
        [0,'Signal the crew','Raise the lantern.'],
        [1,'Sound the bell','Alert the harbour patrol.'],
        [2,'Shield the pier','Raise the harbour barricade.'],
        [3,'Summon the tide','Flood the lower quay.']
    ]){
        await click('Add custom')
        await wait(`document.querySelectorAll('.wizard-workspace label span').length>0 && [...document.querySelectorAll('.wizard-workspace label span')].filter(el=>el.textContent==='Action name').length===${++totalActions}`)
        await fill('Action name',name)
        await fill('Action description',description)
        await fill('Action cost',cost)
        if(cost==='reaction')await fill('Trigger','A sailor falls overboard')
    }
    await click('Passives · 0')
    await click('Add custom')
    await wait(`[...document.querySelectorAll('.wizard-workspace label span')].filter(el=>el.textContent==='Name').length===2`)
    await fill('Name','Shell armour')
    await click('Flat modifier')
    await wait(has('Applies to'))
    await fill('All conditions (comma-separated)','self:in-water')
    await fill('Modifier or @actor.level','@actor.level')
    await shots('monster-automation')
    await click('Save to library')
    await wait(has('Suggest rules · Sound the bell'))
    await wait(has('Shell armour'))
    await wait(has('Ranged · 60 ft maximum'))
    const pips = "[...document.querySelectorAll('[data-action-pips]')]"
    assert.deepEqual(await evaluate(pips+'.map(el=>el.getAttribute("aria-label"))'),
        ['Catch the line, Reaction','Signal the crew, Free action','Sound the bell, 1 action','Shield the pier, 2 actions','Summon the tide, 3 actions'])
    assert.deepEqual(await evaluate(pips+'.map(el=>getComputedStyle(el, "::before").width)'),
        ['16px','16px','16px','24px','32px'])
    for(const term of ['elite','Manual · In fog','Sea light','self:in-water','@actor.level','A sailor falls overboard','1d4 bleed · persistent'])await wait(has(term))
    await wait(has('Actors → PWQ Exports'))
    await shots('monster-review')
    await click('Back to library')
    await wait(has('Tidewatch Sentinel · Saved'))
    await shots('library')
    await click('Up one level')
    await click('Up one level')
    await click('Coast · 1')
    await click('Guardians · 1')
    await click('Tidewatch Sentinel · Saved')
    await wait(has('Shell armour'))
    await wait(has('Ranged · 60 ft maximum'))
    assert.deepEqual(await evaluate(pips+'.slice(0,2).map(el=>el.title)'), ['Reaction','Free action'])
    await shots('monster')
    await host.visit(url+'wizard')
    await wait(has('Coast · 1'))
    await checkWorkspace()
    await shots('library-root')
    for(const [scope,name,collection] of [['personal','Moonlit Diver','Seafarers'],['workspace','Coral Drake','Reef']]){
        await click('Monster')
        await fill('Name',name)
        await fill('Save in',scope)
        await fill('Collection',collection)
        if(scope==='workspace')await click('Share with workspace GMs')
        await click('Save to library')
        await wait(has('Monster saved to its collection.'))
    }
    await click('Monster collections')
    await wait(has('Moonlit Diver · Level 1'))
    await wait(has('Coral Drake · Level 1'))
    await click('Back to library')
    await click('Encounter')
    await fill('Name','The flooded reef')
    await click('Browse monsters')
    await wait(has('Tidewatch Sentinel · Level 4'))
    await click('Filter monsters')
    await wait(has('Sources'))
    await shots('bestiary')
    await click('Workspace')
    await wait(has('Coral Drake · Level 1'))
    assert.equal(await evaluate(has('Moonlit Diver')),false)
    await click('Personal')
    await wait(has('Moonlit Diver · Level 1'))
    assert.equal(await evaluate(has('Beacon guard')),false)
    await click('Clear filters')
    await wait(has('Tidewatch Sentinel · Level 4'))
    await click('Campaign')
    await wait(has('Tidewatch Sentinel · Level 4'))
    assert.equal(await evaluate(has('Coral Drake')),false)
    await click('Tidewatch Sentinel · Level 4 · Elite · Campaign / Coast/Guardians')
    await wait(has('Browse monsters'))
    await click('Check balance')
    await wait(has('Tidewatch Sentinel'))
    await click('Return to draft')
    await click('Discard edits')
    await click('Browse templates')
    await click('Search packs')
    await wait(has('Beacon guard 20'))
    assert.equal(await evaluate(has(templateTitle)),false)
    await wait(has('Tales of the Old Pier · Legacy'))
    await click('Next page')
    await wait(has(templateTitle))
    assert.equal(await evaluate(has('Beacon guard 20')),false)
    const option=(scope,name)=>`[...document.querySelectorAll("button[data-control]")].find(el=>
        el.closest(${JSON.stringify(scope)}) && el.textContent.includes(${JSON.stringify(name)}))`
    await wait(has('Coastal Creatures · Remaster'))
    await click('Remaster Only')
    await wait(`[...document.querySelectorAll('button')].some(el=>el.textContent==='Remaster Only' && el.getAttribute('aria-pressed')==='true')`)
    await wait(option('.wizard-workspace',templateTitle)+'!=null')
    assert.equal(await evaluate(has('Tales of the Old Pier')),false)
    assert.equal(await evaluate(has('Previous page')),false)
    await shots('remaster')
    await evaluate(option('.wizard-workspace',templateTitle)+'.click()')
    await wait(has('Use as template'))
    await wait(option('.wizard-template-pick','Harbour cry')+'!=null')
    await wait(option('.wizard-template-pick','Gale')+'!=null')
    if(policyCatalogue)assert.equal(await evaluate(has(templateProse)),false)
    else await wait(has(templateProse))
    await wait(has('Beacon magic · 2 spells'))
    await wait(has('Action descriptions needed · 2'))
    await click('Skip undescribed actions')
    await wait('!'+has('Action descriptions needed'))
    await evaluate(option('.wizard-template-pick','Harbour cry')+'.click()')
    await wait(has('Action descriptions needed · 1'))
    await shots('template')
    await click('Use as template')
    await wait(has('Actions · 1'))
    await wait(has('Spellcasting · 1 · 2 spells'))
    await wait(has('[[Fireball|Spell]]'))
    await fill('Name',templateCopy)
    if(policyCatalogue)await fill('Description',templateProse)
    const descriptions=`[...document.querySelectorAll('.wizard-workspace label')].filter(el=>el.querySelector('span')?.textContent==='Action description')`
    await wait(descriptions+'.length===1')
    assert.equal(await evaluate(descriptions+'[0].querySelector("textarea,input").value'),'')
    await click('Save to library')
    await wait(has('Add a description for Harbour cry'))
    const warning='Warn the harbour patrol of a sudden [[Swell]].'
    await fill('Action description',warning)
    await click('Save to library')
    await wait(has('Coastal Creatures · ORC'))
    assert.equal(await evaluate(has('Suggest rules · Harbour cry')),false)
    await click('Licenses')
    await wait(has('TX 9-307-067 Attribution Notice Reserved Material'))
    await click('Licenses')
    await wait(has(warning))
    assert.equal(await evaluate(has('Gale')),false)
    assert.deepEqual(await evaluate(pips+'.map(el=>el.getAttribute("aria-label"))'),['Harbour cry, 1 action'])
    for(const inherited of [templateProse,...(policyCatalogue?[]:['Feel incoming squalls.']),'Flare · Rank 1 × 2','Swell · Rank 2 × 1'])await wait(has(inherited))
    await shots('template-copy')
    await shots('template-spells')
    await click('Back to library')
    await wait(has(templateCopy+' · Saved'))
    console.log('Campaign GM, encounter evaluation, saved monster rules, library navigation and selective template copying passed')
    return binding
}

const cache=await mkdtemp(join(tmpdir(),'pwq-template-index-'))
try{
    const path=join(cache,'pf2e.json')
    await writeFile(path,JSON.stringify(syntheticIndex()),{mode:0o600})
    await withPreviews(exercise,{PWQ_BASE_PATH:prefix,PWQ_PF2E_CACHE:path,PWQ_RELAY_ORIGINS:'https://relay.example'})
}finally{
    await rm(cache,{recursive:true,force:true})
}
