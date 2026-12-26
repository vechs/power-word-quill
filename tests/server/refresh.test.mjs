// Exercise the shipped browser controller with deliberately reordered fetches.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const app=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')

function library() {
    const pending=[]
    const context={
        document:{getElementById:()=>({})},
        sessionStorage:{getItem:()=>null},
        fetch:()=>Promise.resolve({ok:false}),
        pending
    }
    const api=runInNewContext(app+`
        workspace={id:'workspace'}
        renderSessions=()=>{}
        draw=()=>{}
        request=()=>new Promise((resolve,reject)=>pending.push({resolve,reject}))
        ;({refresh, current:()=>selected?.revision})
    `,context)
    return {pending,...api}
}

for(const failure of [false,true]){
    test('late catalogue '+(failure?'failure':'success')+' leaves newer revision visible',async()=>{
        const {refresh,pending,current}=library()
        const first=refresh()
        const second=refresh()
        pending[1].resolve({sessions:[{id:'session',revision:2}]})
        await second
        if(failure)pending[0].reject(Error('offline'))
        else pending[0].resolve({sessions:[{id:'session',revision:1}]})
        await first
        assert.equal(current(),2)
    })
}
