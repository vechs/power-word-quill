// The same synthetic actions must reach the same user-visible state in the
// GPUI portal's accessible controls and the hybrid browser's HTML controls.
// Read labels and selections only. Never read action handles or record IDs.
import assert from 'node:assert/strict'

function inspectGraph(){
    const selector=document.querySelector('select[aria-label="Centre graph on entry"]')
    const inspector=selector.closest('[data-card]')
    return {
        centre:selector.selectedOptions[0].textContent,
        title:inspector.querySelector('h2').textContent,
        readouts:[...inspector.querySelectorAll('small')].map(el=>el.textContent),
        controls:[...inspector.parentElement.querySelectorAll('button[data-control]')].map(el=>({
            label:el.getAttribute('aria-label')||el.textContent,
            pressed:el.getAttribute('aria-pressed')==='true',
            disabled:el.disabled
        }))
    }
}

export async function graphBehaviour({evaluate,wait},captureSaved){
    const history=[]
    const selector=`document.querySelector('select[aria-label="Centre graph on entry"]')`
    const step=async(label,expected=label)=>{
        const target=JSON.stringify(label)
        const button='[...document.querySelectorAll("button[data-control]")].find(b=>(b.getAttribute("aria-label")||b.textContent)==='+target+')'
        assert(await evaluate(button+'?.disabled===false'),'Expected enabled '+label)
        await evaluate(button+'.click()')
        await wait(`[...document.querySelectorAll('button[aria-pressed=true],small[data-control]')].some(el=>el.textContent===${JSON.stringify(expected)})`)
        const state=await evaluate('('+inspectGraph+')()')
        assert.equal(state.centre,state.title,label+' must update the inspector')
        history.push({label,state})
        return state
    }
    await step('Relationships')
    const incoming=await step('Incoming')
    // This fixture contains ordinary links. A relationship editor must never
    // infer private edge types from shared text or titles.
    assert(!incoming.controls.some(c=>['Member of','Depends on','Owns'].includes(c.label)))
    assert(incoming.readouts.includes('← Incoming'))
    assert(!incoming.readouts.includes('→ Outgoing'))
    const outgoing=await step('Outgoing')
    assert(outgoing.readouts.includes('→ Outgoing'))
    assert(!outgoing.readouts.includes('← Incoming'))
    const both=await step('Both directions')
    assert(both.readouts.includes('↔ Both directions'))
    await step('Two hops')
    const layers=await step('Layers','Layers · 4')
    assert(!layers.controls.some(c=>c.label==='Two hops' && c.pressed),'Layers must clear Two hops')
    for(const [button,values] of [
        ['More layers',[5,6,7,8]],
        ['Fewer layers',[7,6,5,4,3,2,1]],
        ['Zoom in',[115,130,145]],
        ['Zoom out',[130,115,100,85]]
    ]){
        let state
        for(const value of values)state=await step(button,button.startsWith('Zoom')?value+'%':'Layers · '+value)
        assert(state.controls.some(c=>c.label===button && c.disabled),button+' must stop at its limit')
    }
    await evaluate(`(()=>{
        const el=${selector}
        el.selectedIndex=[...el.options].findIndex(o=>o.textContent==='Mira Vale')
        el.dispatchEvent(new Event('change',{bubbles:true}))
    })()`)
    for(const [label,centre] of [['Select','Mira Vale'],['Back',layers.centre],['Forward','Mira Vale']]){
        if(label!=='Select')await evaluate(`[...document.querySelectorAll('button[data-control]')].find(b=>b.textContent==='${label}').click()`)
        await wait(`${selector}.closest('[data-card]').querySelector('h2').textContent===${JSON.stringify(centre)}`)
        const state=await evaluate('('+inspectGraph+')()')
        assert.equal(state.centre,centre)
        assert(state.readouts.includes('85%') && state.readouts.includes('Layers · 1'),label+' must preserve the view')
        history.push({label,state})
    }
    const saved=JSON.stringify('Mira Vale · ↔ Layers · 1 · 85%')
    const find=target=>'[...document.querySelectorAll("button[data-control]")].find(b=>(b.getAttribute("aria-label")||b.textContent)==='+target+')'
    await evaluate(find('"Save view"')+'.click()')
    await wait('!!'+find(saved))
    await captureSaved?.()
    await step('Zoom in','100%')
    await evaluate(find(saved)+'.click()')
    await wait('[...document.querySelectorAll("small[data-control]")].some(el=>el.textContent==="85%")')
    const restored=await evaluate('('+inspectGraph+')()')
    assert.equal(restored.centre,'Mira Vale')
    history.push({label:'Restore saved view',state:restored})
    await evaluate(find('"Remove · "+'+saved)+'.click()')
    await wait('!'+find(saved))
    return history
}
