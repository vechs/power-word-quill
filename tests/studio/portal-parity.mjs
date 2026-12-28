// Run from the repository root after building --portal and --hybrid, with
// PWQ_SERVER pointing to a portal-capable server. Use disposable demo servers
// and fresh browser profiles only. Keep all screenshot evidence under dist/.
import assert from 'node:assert/strict'
import {mkdir,writeFile} from 'node:fs/promises'
import {isDeepStrictEqual} from 'node:util'
import {setTimeout as delay} from 'node:timers/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve,activate} from './portal-host.mjs'
import {differences,drift,screenshot} from './portal-pixels.mjs'

const out='dist/portal-parity'
const screens=[
    ['Transcript'], ['Journal','Knowledge'], ['Board','Board'],
    ['Timeline','Timeline'], ['Notebook','Notebook'], ['Graph','Knowledge','Graph']
]

// The GPUI shell moves the navigation out of the canvas. Compare shared Rust
// action order by handle, without comparing the opaque handle values themselves.
function inspect(){
    const controls=[...document.querySelectorAll('button[data-control],input[data-control],select[data-control],textarea[data-control]')]
        .sort((a,b)=>Number(a.dataset.control)-Number(b.dataset.control))
    return controls.map(el=>({
        type:el.type,
        name:el.getAttribute('aria-label')||el.textContent,
        pressed:el.getAttribute('aria-pressed'),
        disabled:el.disabled,
        options:el.options?[...el.options].map(o=>[o.textContent,o.selected,o.disabled]):null,
        glyph:el.closest('[data-section-tabs],[data-knowledge-nav]')?el.style.getPropertyValue('--glyph'):null
    }))
}

// A single missing 16px icon can hide a compact action entirely without
// materially changing the full-page histogram.
function inspectHybrid(){
    const issues=[]
    const reader=document.querySelector('#pwq-reader')
    if(reader.scrollWidth > reader.clientWidth+1)issues.push('horizontal overflow')
    const icons=reader.querySelectorAll('[data-theme-cycle],[data-line-action],:is(.lane,.event) [data-tile] .category')
    for(const el of icons){
        const style=getComputedStyle(el,'::before')
        if(!el.hasAttribute('data-glyph') || style.maskImage==='none' ||
           style.display==='none' || !(parseFloat(style.width)>0 && parseFloat(style.height)>0)){
            issues.push('missing icon')
            break
        }
        if(el.tagName==='BUTTON' && !el.getAttribute('aria-label')){
            issues.push('unnamed compact action')
            break
        }
    }
    if(!reader.querySelector('[data-theme-cycle]'))issues.push('missing theme switch')
    return issues
}

function palette(){
    const style=getComputedStyle(document.querySelector('#pwq-reader > div'))
    return Object.fromEntries(['paper','panel','die','sidebar'].map(key=>{
        const value=style.getPropertyValue('--pwq-'+key).trim()
        if(!/^#[0-9a-f]{6}$/i.test(value))throw Error('Missing design token '+key)
        return [key,parseInt(value.slice(1),16)]
    }))
}

const failures=[]
await mkdir(out,{recursive:true})
for(const [browser,launch] of [['chrome',withBrowser],['firefox',withFirefox]]){
    const reference=new Map(), report={}
    for(const variant of ['portal','hybrid']){
        const hybrid=variant==='hybrid'
        process.env.PWQ_PORTAL_DIR='dist/'+variant
        await serve(null,url=>launch(url+'#pwq-demo',async host=>{
            const {evaluate,wait,capture}=host
            await wait('document.querySelectorAll("article").length===12 && document.querySelector("#pwq-loading")?.hidden')
            await wait(hybrid?'document.querySelector("body.hybrid #pwq-reader")':'document.querySelector("body > canvas") && document.querySelector("#pwq-navigation")')
            assert.deepEqual(await evaluate('[innerWidth,innerHeight]'),[1360,850])
            for(const [page,...steps] of screens){
                for(const step of steps)await activate(host,step)
                await wait(`[...document.querySelectorAll('button[aria-pressed=true]')].some(b=>b.textContent==='${page}')`)
                if(hybrid){
                    if(page==='Graph')await wait('document.body.classList.contains("graph-ready")')
                    else assert.equal(await evaluate('!!document.querySelector("body > canvas")'),false,'GPU started before Graph')
                }
                // The GPUI scene is painted asynchronously after publishing the controls.
                await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
                await delay(220)
                const path=out+'/'+browser+'-'+variant+'-'+page.toLowerCase()+'.png'
                await capture(path)
                const controls=await evaluate('('+inspect+')()')
                assert(controls.some(c=>c.glyph),'Expected shared navigation masks')
                if(!hybrid){
                    reference.set(page,{path,controls})
                    continue
                }
                for(const issue of await evaluate('('+inspectHybrid+')()'))
                    failures.push(browser+' '+page+' '+issue)
                const old=reference.get(page)
                if(!isDeepStrictEqual(controls,old.controls)){
                    const i=controls.findIndex((control,i)=>!isDeepStrictEqual(control,old.controls[i]))
                    failures.push(browser+' '+page+' control '+(i<0?controls.length:i)+' label, state or glyph')
                }
                const colours=await evaluate('('+palette+')()')
                const a=await screenshot(evaluate,old.path,colours)
                const b=await screenshot(evaluate,path,colours)
                report[page]=differences(a,b)
                const issues=drift(a,b)
                console.log(browser,page,issues.length?issues.join(', '):'visual match')
                for(const issue of issues)failures.push(browser+' '+page+' '+issue)
            }
        }))
    }
    await writeFile(out+'/'+browser+'.json',JSON.stringify(report,null,2)+'\n')
}
assert.deepEqual(failures,[],'Review matching GPUI and hybrid captures under '+out+'\n'+failures.join('\n'))
