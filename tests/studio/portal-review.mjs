import {withBrowser} from './browser.mjs'
import {setTimeout as delay} from 'node:timers/promises'
import {mkdir} from 'node:fs/promises'

// Local synthetic previews only. Coordinate-based captures need visual review
// after changing the layout. Print roles and counts without logging text.
await mkdir('dist/review',{recursive:true})
const demo='http://127.0.0.1:8711/demo', origin='http://127.0.0.1:8710/'
await withBrowser(demo+'#pwq-demo',async({click,evaluate,call,capture,visit,wait})=>{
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
  await click(225,285);await shot('portal-line')
  await esc()
  for(const [name,x] of [['timeline',645],['board',455],['graph',544],['notebook',360]]){
    await click(x,100);await shot('portal-'+name)
  }
  await click(770,100);await shot('portal-draft')
  await metrics(390,844);await shot('portal-draft-390')
  await esc()
  await metrics(1360,850)
  await delay(350);await click(544,100);await delay(250)
  await metrics(390,844);await shot('portal-graph-390')
  await metrics(768,850);await shot('portal-graph-768')
  await metrics(1360,850);await visit(demo+'?review=1#pwq-demo');await ready()
  await metrics(390,844);await shot('portal-transcript-390')
  await metrics(1360,850);await visit(demo+'?classic=1#pwq-demo')
  await wait('document.querySelector(".section-tabs")')
  await shot('classic-transcript')
  await metrics(390,844);await shot('classic-transcript-390')
  for(const [variant,url] of [['portal',origin],['classic',origin+'?classic=1'],['editor',origin+'editor/']]){
    await metrics(1360,850);await visit(url);if(variant==='portal')await ready();else await delay(500)
    await shot(variant+'-login')
    await metrics(390,844);await shot(variant+'-login-390')
  }
})
