import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
import {serve,activate} from './portal-host.mjs'

process.env.PWQ_PORTAL_DIR ??= 'dist/hybrid'

// Use the public controls and synthetic campaign. Neither view needs the GPUI module.
const count=selector=>`document.querySelectorAll(${JSON.stringify(selector)}).length`
const labels=selector=>`[...document.querySelectorAll(${JSON.stringify(selector)})].map(el=>el.textContent)`

async function check(host, browser){
    const {evaluate,wait}=host
    const select=(selector,value)=>evaluate(`(()=>{
        const el=document.querySelector(${JSON.stringify(selector)})
        el.value=${JSON.stringify(value)}
        return el.dispatchEvent(new Event('change',{bubbles:true}))
    })()`)
    await wait(count('#pwq-reader article')+'===12')
    await activate(host,'Knowledge')
    await activate(host,'Board')
    const lanes=count('.lanes .lane')
    await wait(lanes+'===3')
    assert.deepEqual(await evaluate(labels('.lane-header h3')),['Confirmed','Open questions','Player theories'])
    assert.deepEqual(await evaluate(labels('.lane-header small')),['4','7','2'])
    await select('.board-tools select:last-child','Open questions')
    await wait(lanes+'===1')
    assert.equal(await evaluate(count('.lane [data-tile]')),7)
    await select('.board-tools select:last-child','')
    await wait(lanes+'===3')
    await activate(host,'Compact cards')
    await wait(count('.lane .compact-card')+'===13')
    await activate(host,'Detailed cards')
    await wait(count('.lane .compact-card')+'===0')
    await activate(host,'Focus column')
    await wait(lanes+'===1')
    assert.equal(await evaluate(count('.lane [data-tile]')),4)
    await activate(host,'Restore columns')
    await wait(lanes+'===3')
    await select('.board-tools select','Category')
    await wait(lanes+'===10')
    await select('.board-tools select','Quests')
    await wait(lanes+'===4')
    await activate(host,'Hide empty columns')
    await wait(lanes+'===1')
    assert.deepEqual(await evaluate(labels('.lane .title')),['The missing ferry'])

    await activate(host,'Timeline')
    const events=count('.story .event')
    const titles=labels('.event .title')
    const selected=labels('.story-inspector h2')+'[0]'
    await wait(events+'===13')
    assert.equal(await evaluate(selected),'The keeper’s oath')
    await evaluate('document.querySelectorAll(".event [data-tile]")[1].click()')
    await wait(selected+'==="Lantern Guild"')
    await activate(host,'In-world dates')
    await wait(events+'===10')
    await select('.timeline-header select','Newest first')
    await wait(titles+'[0]==="A bell in the fog"')
    await activate(host,'Filters · 0')
    await activate(host,'Date range')
    await wait(count('.story input[type=date]')+'===2')
    await evaluate(`[...document.querySelectorAll('.story input[type=date]')].forEach((input,i)=>{
        input.value=['2026-10-18','2026-10-19'][i]
        input.dispatchEvent(new Event('input',{bubbles:true}))
    })`)
    await activate(host,'Apply dates')
    await wait(events+'===3')
    assert.deepEqual((await evaluate(titles)).sort(),['The Hollow Beacon','The last crossing','The missing ferry'])
    await activate(host,'Timeline bars')
    await wait(count('.event.bar')+'===3')
    await activate(host,'Date range')
    await wait(events+'===10')
    await activate(host,'Recording dates')
    await wait(events+'===5')
    assert.deepEqual(await evaluate(labels('.moment time')),Array(5).fill('Undated'))
    await activate(host,'Done')
    await activate(host,'Custom calendar')
    await wait(count('.calendar-settings input')+'===3')
    await evaluate(`[...document.querySelectorAll('.calendar-settings input')].forEach((input,i)=>{
        input.value=['Lantern year','Dawn=32, Ember=40, Frost=30','Sun, Moon, Star, Tide, Sky'][i]
        input.dispatchEvent(new Event('input',{bubbles:true}))
    })`)
    await activate(host,'Save calendar')
    await wait(count('.story-week button')+'>0')
    assert.deepEqual(await evaluate(labels('.story-week:first-child small')),['Sun','Moon','Star','Tide','Sky'])
    await mkdir('dist/preparation',{recursive:true})
    await host.capture('dist/preparation/'+browser+'-calendar.png')
    await evaluate('document.querySelector(".story-week button").click()')
    await wait(events+'===1')
    await activate(host,'Recording dates')
    await wait(events+'===5')
    assert.equal(await evaluate(count('.story-grid')),0)
    await activate(host,'Custom calendar')
    await activate(host,'Use Gregorian')
    await wait(events+'===10')
    assert.equal(await evaluate(count('body > canvas')),0)
}

await serve(null,async url=>{
    for (const browser of [withBrowser,withFirefox]){
        await browser(url+'#pwq-demo',host=>check(host,browser===withBrowser?'chrome':'firefox'))
        console.log(browser.name+' passed Knowledge Board and Timeline')
    }
})
