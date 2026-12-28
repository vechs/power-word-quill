import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {setTimeout as delay} from 'node:timers/promises'

const mib=1024*1024
// Only process IDs and RSS, no command lines. Sum includes shared pages more
// than once, and all browser services. Never add V8 or WASM sizes to this sum.
function memorySample(root){
    const pids=[]
    const table=execFileSync('ps',['-axo','pid=,ppid=,rss='],{encoding:'utf8'}).trim()
        .split('\n').map(line=>line.trim().split(/\s+/).map(Number))
    const sum=pid=>{
        const own=table.find(row=>row[0]===pid)
        assert(own, 'Browser process is missing')
        pids.push(String(pid))
        return own[2]+table.filter(row=>row[1]===pid).reduce((acc,row)=>acc+sum(row[0]),0)
    }
    const result={rss:sum(root)/1024}
    if(process.platform==='darwin'){
        const report=execFileSync('/usr/bin/footprint',['--noCategories','-f','bytes',...pids],{encoding:'utf8',stdio:['ignore','pipe','ignore']})
        const totals=[...report.matchAll(/phys_footprint: (\d+) B/g)]
        if(totals.length===pids.length)result.physical=totals.reduce((n,m)=>n+Number(m[1]),0)/mib
    }
    return result
}

export async function browserMemory(pid){
    // Allow presentation and the initial burst of background work to
    // finish. Retry only when a helper exited between ps and footprint.
    await delay(650)
    let result=memorySample(pid)
    if(process.platform==='darwin'){
        for(let i=0;!result.physical && i<3;i++){
            await delay(120)
            result=memorySample(pid)
        }
        assert(result.physical,'Incomplete process footprint')
    }
    return result
}
