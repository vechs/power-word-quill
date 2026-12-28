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
export async function withPreviews(run){
    const dir=await mkdtemp('/tmp/pwq-benchmark-')
    const data=join(dir,'pg')
    const pg=(cmd,...args)=>execFileSync(cmd,args,{stdio:'inherit',env:{PATH:process.env.PATH,LC_ALL:'C'}})
    try{
        pg('initdb','-D',data,'-A','trust','-U','portal','-E','UTF8','--no-sync')
        pg('pg_ctl','-D',data,'-l',join(dir,'log'),'-o',"-h '' -k "+dir+' -p 55333','-w','start')
        try {
            await serve({PWQ_ADMIN_PASSWORD:randomUUID(),PWQ_REQUIRE_INVITATION:'false',
                PWQ_DATABASE_URL:'postgresql://portal@localhost:55333/postgres?host='+dir,
                PWQ_MEDIA_DIR:join(dir,'media')}, origin=>serve(null,demo=>run(origin,demo)))
        }finally{
            pg('pg_ctl','-D',data,'-w','stop')
        }
    }finally{await rm(dir,{recursive:true,force:true})}
}

// Use the accessible control's current binding. No private application state.
export async function activate({evaluate,wait},label){
    const selector=`[...document.querySelectorAll('canvas button')].find(el=>el.textContent===${JSON.stringify(label)})`
    await wait(selector+'!=null')
    await evaluate(selector+'.click()')
}
