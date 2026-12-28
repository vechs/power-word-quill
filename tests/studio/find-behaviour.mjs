// Run after synthetic workspace captures in both builds. The GPUI reader
// exposes the same live controller to accessible keyboard and pointer input.
import assert from 'node:assert/strict'
export async function findBehaviour({evaluate,wait,click}){
    const input='document.querySelector("#pwq-reader [data-find] input")'
    const menu='document.querySelector("#pwq-reader [data-find] [role=listbox]")'
    const expanded=input+'.getAttribute("aria-expanded")==="true"'
    const type=text=>evaluate(`(()=>{
        const el=${input}
        el.focus()
        el.value=${JSON.stringify(text)}
        el.dispatchEvent(new Event('input',{bubbles:true}))
    })()`)
    const press=key=>evaluate(`${input}.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,cancelable:true,key:${JSON.stringify(key)}}))`)
    await wait('document.querySelector("[data-find] input")')
    if(!await evaluate(input+'!=null'))await evaluate('document.querySelector("#pwq-switch").click()')
    await wait(input)
    await type('?')
    await wait(expanded)
    assert.equal(await evaluate('document.querySelectorAll("article").length'),12)
    await press('ArrowDown')
    await wait(`${menu}.querySelector('[aria-selected=true]')?.textContent==='concept:'`)
    await press('Enter')
    await wait(`${input}.value==='concept:' && ${expanded}`)
    assert(await evaluate(`document.activeElement===${input} && ${input}.selectionStart===8`))
    await press('Escape')
    await wait('!('+expanded+')')
    assert.equal(await evaluate(input+'.value'),'concept:')
    await type('?')
    await wait(expanded)
    const coords=await evaluate(`(()=>{
        const option=[...${menu}.children].find(el=>el.textContent==='tag:')
        option.scrollIntoView({block:'nearest'})
        const r=option.getBoundingClientRect()
        return [Math.round(r.x+r.width/2),Math.round(r.y+r.height/2)]
    })()`)
    await click(...coords)
    await wait(`${input}.value==='tag:' && ${expanded}`)
    await press('ArrowDown')
    await wait(`${menu}.querySelector('[aria-selected=true]')?.textContent.includes('In Character')`)
    await press('Enter')
    await wait(`${input}.value==='tag:ic' && !(${expanded})`)
    assert(await evaluate('document.querySelectorAll("article").length<12'))
}
