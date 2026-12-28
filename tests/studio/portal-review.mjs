import {activate,withPreviews} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {setTimeout as delay} from 'node:timers/promises'
import {mkdir} from 'node:fs/promises'

// Local synthetic previews only. Coordinate-based captures need visual review
// after changing the layout. Print roles and counts without logging text.
await mkdir('dist/review',{recursive:true})
await withPreviews(async (origin,demo)=>{
await withBrowser(demo+'#pwq-demo',async({evaluate,call,capture,visit,wait})=>{
  const metrics=(width,height)=>call('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false})
  const ready=async()=>{await wait('document.querySelector("#pwq-loading")?.hidden && (document.querySelector("canvas")?.width || document.querySelector("#pwq-reader form"))');await delay(360)}
  const shot=async label=>{
    await delay(280)
    await capture('dist/review/'+label+'.png')
    const {nodes}=await call('Accessibility.getFullAXTree')
    const roles={}
    for(const {role,ignored} of nodes)if(!ignored)roles[role.value]=(roles[role.value]||0)+1
    console.log(label,JSON.stringify(roles))
  }
  const esc=async()=>{
    for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key:'Escape',code:'Escape',windowsVirtualKeyCode:27})
    await delay(260)
  }
  await ready()
  await shot('portal-transcript')
  const press=label=>activate({evaluate,wait},label)
  await press('Edit');await shot('portal-line')
  await esc()
  await press('Knowledge')
  for(const name of ['Timeline','Board','Graph','Notebook']){
    await press(name);await shot('portal-'+name.toLowerCase())
  }
  await press('New note');await shot('portal-draft')
  await metrics(390,844);await shot('portal-draft-390')
  await esc()
  await metrics(1360,850)
  await delay(350);await press('Knowledge');await press('Graph');await delay(250)
  await metrics(390,844);await shot('portal-graph-390')
  await metrics(768,850);await shot('portal-graph-768')
  await metrics(1360,850);await visit(demo+'?review=1#pwq-demo');await ready()
  await metrics(390,844);await shot('portal-transcript-390')
  await metrics(1360,850);await visit(demo+'?classic=1#pwq-demo')
  await wait('document.querySelector(".section-tabs")')
  await shot('classic-transcript')
  await metrics(390,844);await shot('classic-transcript-390')
  for(const [variant,url] of [['portal',origin],['classic',origin+'?classic=1']]){
    await metrics(1360,850);await visit(url);if(variant==='portal')await ready();else await delay(500)
    await shot(variant+'-login')
    await metrics(390,844);await shot(variant+'-login-390')
  }
})
})
