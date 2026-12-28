// Exercise the real highlight draft in each browser without publishing a change.
import assert from 'node:assert/strict'
import {activate} from './portal-host.mjs'

export async function swatchBehaviour(host,hybrid){
    const {wait,evaluate}=host
    await activate(host,'Highlight')
    await wait('document.querySelectorAll("[role=dialog] button[data-swatch]").length===11')
    const selected='document.querySelector(\'[data-swatch][aria-pressed=true]\')?.dataset.swatch'
    assert.equal(await evaluate(selected),'0')
    const rows=await evaluate(`Array.from(document.querySelectorAll('[data-swatch-grid] [data-row]'),
        row=>Array.from(row.children,b=>[b.dataset.swatch,b.getAttribute('aria-label'),b.style.getPropertyValue('--fill')]))`)
    assert.deepEqual(rows.map(row=>row.map(b=>b[0])),[['1','2','3','4','5'],['6','7','8','9','10']])
    assert(rows.flat().every(([,name,ink])=>name && ink))
    if(hybrid){
        assert.equal(await evaluate(`new Set(Array.from(document.querySelectorAll('[data-swatch-grid] [data-row] button'),
            b=>b.getBoundingClientRect().top)).size`),2)
        await evaluate(`(()=>{
            const start=document.querySelector('[data-swatch="2"]')
            start.focus()
            start.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:'ArrowDown'}))
        })()`)
        assert.equal(await evaluate('document.activeElement.dataset.swatch'),'7')
        assert.equal(await evaluate(selected),'0')
    }
    for(const number of ['7','10','0']){
        await evaluate(`document.querySelector('[data-swatch="${number}"]').click()`)
        await wait(selected+'==="'+number+'"')
        assert.equal(await evaluate(`document.querySelectorAll('[data-swatch][aria-pressed=true] [data-glyph]').length`),1)
    }
    await activate(host,'Close')
    await wait('!document.querySelector("[role=dialog]")')
}
