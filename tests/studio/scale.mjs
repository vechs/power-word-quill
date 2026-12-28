// Observe linear-memory capacity over repeated tab and editor lifecycles.
// Force the same tab and focus at checkpoints. Capacity is a high-water mark.
import assert from 'node:assert/strict'
import {serve} from './serve.mjs'
import {withBrowser} from './browser.mjs'
const server=await serve(undefined,'studio',10000)
try {
    await withBrowser(server.url,async({evaluate,click,wait,call})=>{
        const state='document.body.dataset'
        const linear=()=>evaluate('Number('+state+'.linear)')
        await wait(state+'.count === "10013"')
        const checkpoints=[await linear()]
        for(let i=0;i<10;i++){
            for(const [x,name] of [[246,'Board'],[405,'Timeline'],[321,'Graph'],[500,'Transfer'],[156,'Journal']]){
                await click(x,81)
                await wait(state+'.tab === "'+name+'"')
            }
            await click(1299,80)
            await wait(state+'.editing === "true"')
            await click(941,380)
            await wait(state+'.editing === "false"')
            checkpoints.push(await linear())
        }
        console.log('Linear capacity after each cycle (bytes)', checkpoints)
        assert.equal(await evaluate(state+'.count'),'10013')
        await click(1160,28)
        await evaluate('new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(()=>r(true))))')
        await call('Input.insertText',{text:'Passage 9999'})
        await wait(state+'.count === "1"')
        console.log('10,013 entries, 10 navigation and draft cycles, final search passed')
    })
}finally{server.close()}
