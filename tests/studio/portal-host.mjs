import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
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
