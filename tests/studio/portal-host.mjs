import assert from 'node:assert/strict'
import {randomUUID} from 'node:crypto'
import {mkdtemp,rm} from 'node:fs/promises'
import {join} from 'node:path'
import {spawn,execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'

export async function serve(config, run) {
    const env = {PATH:process.env.PATH, PWQ_PORTAL_DIR:process.env.PWQ_PORTAL_DIR || 'dist/portal',
        PWQ_LISTEN:'127.0.0.1:0', ...config}
    if(process.env.PWQ_PORTAL_DIR==='')delete env.PWQ_PORTAL_DIR
    const child = spawn(process.env.PWQ_SERVER || 'target/server/debug/quill_server',
        config ? [] : ['--demo-only'], {env,stdio:['ignore','pipe','inherit']})
    const exit = once(child,'exit')
    try {
        const lines = createInterface({input:child.stdout})
        const [line] = await Promise.race([once(lines,'line'),exit.then(()=>[''])])
        assert.match(line,/127\.0\.0\.1:\d+$/)
        await run('http://' + line.split(' ').at(-1) + (config ? '/' : '/demo'))
    } finally {
        child.kill()
        await exit
    }
}

// Isolate every server test from user accounts and existing campaigns.
export async function withPreviews(run,config={}){
    const dir=await mkdtemp('/tmp/pwq-benchmark-')
    const data=join(dir,'pg')
    const password=randomUUID()
    const pg=(cmd,...args)=>execFileSync(cmd,args,{stdio:'inherit',env:{PATH:process.env.PATH,LC_ALL:'C'}})
    try{
        pg('initdb','-D',data,'-A','trust','-U','portal','-E','UTF8','--no-sync')
        pg('pg_ctl','-D',data,'-l',join(dir,'log'),'-o',"-h '' -k "+dir+' -p 55333','-w','start')
        try {
            const settings={PWQ_ADMIN_PASSWORD:password,PWQ_REQUIRE_INVITATION:'false',
                PWQ_DATABASE_URL:'postgresql://portal@localhost:55333/postgres?host='+dir,
                PWQ_MEDIA_DIR:join(dir,'media'),...config}
            // Some bindings require campaign identifiers generated during setup.
            const replica=(extra,check)=>serve({...settings,...extra},check)
            await serve(settings,origin=>serve(null,demo=>run(origin,demo,password,replica)))
        }finally{
            pg('pg_ctl','-D',data,'-w','stop')
        }
    }finally{await rm(dir,{recursive:true,force:true})}
}

// Use the accessible control's current binding. No private application state.
export async function activate({wait},label){
    // A reconnect can replace the row between separate browser calls. Resolve
    // and click in one task, and only repeat while no control was activated.
    await wait(`(()=>{
        const button=[...document.querySelectorAll('button[data-control]:enabled')]
            .find(el=>el.textContent===${JSON.stringify(label)})
        if(!button)return false
        button.click()
        return true
    })()`)
}

// Hit the real control at its current CSS position, including drawable rows.
// Layout can change with the available width, font and Knowledge subview.
export async function clickNavigation({evaluate,click,wait},label){
    const match=`[...document.querySelectorAll('#pwq-navigation button')].find(el=>el.textContent===${JSON.stringify(label)})`
    await wait(match+'!=null')
    const [x,y]=await evaluate(`(()=>{
        const r=${match}.getBoundingClientRect()
        return [Math.round(r.x+r.width/2),Math.round(r.y+r.height/2)]
    })()`)
    await click(x,y)
}

export async function fill({wait,evaluate},label,value){
    const field=`[...document.querySelectorAll('[role=dialog] label')].find(l=>l.querySelector('span')?.textContent===${JSON.stringify(label)})?.querySelector('input,textarea')`
    await wait(field)
    await evaluate(`(()=>{
        const el=${field}
        el.focus()
        el.value=${JSON.stringify(value)}
        el.dispatchEvent(new Event('input',{bubbles:true}))
    })()`)
}
