// Exercise the final Pages output with the same path prefix and an isolated browser.
import {strict as assert} from 'node:assert'
import {createServer} from 'node:http'
import {mkdir, readFile, realpath} from 'node:fs/promises'
import {extname, resolve, sep} from 'node:path'
import {once} from 'node:events'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'

const root = await realpath('site')
const prefix = '/power-word-quill/'
const types = {'.html':'text/html', '.css':'text/css', '.js':'text/javascript',
    '.png':'image/png', '.webp':'image/webp', '.svg':'image/svg+xml', '.json':'application/json'}
const server = createServer(async (req, res) => {
    try {
        const path = new URL(req.url, 'http://localhost').pathname
        assert(path.startsWith(prefix))
        const file = await realpath(resolve(root, path.slice(prefix.length) + (path.endsWith('/') ? 'index.html' : '')))
        assert(file.startsWith(root + sep))
        const data = await readFile(file)
        res.writeHead(200, {'Content-Type':types[extname(file)] || 'application/octet-stream'}).end(data)
    } catch {
        res.writeHead(404).end()
    }
})
const output = 'dist/docs-tour'
await mkdir(output, {recursive:true})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const base = 'http://127.0.0.1:' + server.address().port + prefix
const firefox = process.argv.includes('--firefox')
const engine = firefox ? 'firefox' : 'chrome'
async function test({visit, call, resize, evaluate, wait, capture}) {
    for (const width of [1360, 390]) {
        if (resize) await resize(width, 850)
        else await call('Emulation.setDeviceMetricsOverride', {width,height:850,deviceScaleFactor:1,mobile:width<600})
        for (const section of ['','gallery','guide/phone','foundry','foundry/wizard','server/operations','server/plans','guide/plugin-library']) {
            await visit(section ? base + section + '/' : base)
            await wait('document.readyState==="complete" && document.querySelector("img[data-tour]") !== null && document.fonts.status==="loaded"')
            const label = engine + '-' + width + '-' + (section || 'home').replace('/', '-')
            assert.equal(await evaluate('innerWidth'), width, label)
            assert(await evaluate('document.documentElement.scrollWidth<=innerWidth+1'), label)
            if (section === '' || section === 'gallery') await capture(output + '/' + label + '-top.png')
            const list = 'document.querySelectorAll("img[data-tour]")'
            const count = await evaluate(list + '.length')
            for (let i=0; i<count; i++) {
                const img = list + '[' + i + ']'
                await evaluate(img + '.scrollIntoView({block:"center",behavior:"instant"})')
                await wait(img + '.complete && ' + img + '.naturalWidth>0')
                assert(await evaluate('((el)=>el.currentSrc.includes(".webp") && el.closest("a")?.href===el.src && el.clientWidth<=innerWidth)(' + img + ')'), label + ' image ' + i)
                if (!i) await capture(output + '/' + label + '.png')
            }
            console.log(label, count, 'linked screenshots')
        }
    }
}
try {
    if (firefox) await withFirefox(base, test, {emulateViewport:true})
    else await withBrowser(base, test)
} finally {
    server.close()
}
