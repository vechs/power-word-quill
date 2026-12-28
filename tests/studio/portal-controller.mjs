// Real demo controllers, isolated Chrome profile, no account or database.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {readFile} from 'node:fs/promises'
import {createServer} from 'node:http'
import {withBrowser} from './browser.mjs'

const file = path => readFile(new URL('../../crates/' + path,import.meta.url),'utf8')
const web = name => file('quill_server/web/' + name)
const icons = await Promise.all(['emoji-add','home','globe','eye','eye-closed'].map(name => web(name+'.svg')))
const modules = await Promise.all(['demo/demo','confirm','player','account','emoji','app'].map(name => web(name+'.js')))
const controller = await file('quill_studio/site/portal-controller.js')
const html = (await web('demo/index.html')).replace('<body>','<body><div id="pwq-controller">')
    .replace('</body>','</div><canvas id="render"></canvas></body>')
const app = `
    import {connectPortal} from '/portal-controller.js'
    const pwqIcons=${JSON.stringify(icons)}
    const lanternCoast=${await web('demo/lantern-coast.json')}
    ${modules.join('\n')}
    window.dispatchAction=connectPortal(json=>{window.snapshot=JSON.parse(json)}, value=>{window.countdown=value})
    window.nodes=()=>{
        const walk=node=>[node,...(node.children||[]).flatMap(walk)]
        return walk(snapshot)
    }
    window.find=(prop,value)=>nodes().find(node=>node[prop]===value)
    window.press=(prop,value)=>dispatchAction(find(prop,value).id,'click')
`
const server = createServer((req,res) => {
    if (req.url === '/') return res.writeHead(200,{'Content-Type':'text/html'}).end(html)
    if (req.url === '/portal-controller.js') return res.writeHead(200,{'Content-Type':'text/javascript'}).end(controller)
    if (req.url === '/demo/app.js') return res.writeHead(200,{'Content-Type':'text/javascript'})
        .end(app)
    res.writeHead(404).end()
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
try {
    await withBrowser('http://127.0.0.1:'+server.address().port+'/', async ({evaluate,wait}) => {
        await wait('window.snapshot && find("key","login")')
        assert.equal(await evaluate('Boolean(find("key","library"))'),false)
        await evaluate(`dispatchAction(find('kind','textinput').id,'input','demo')
            ;dispatchAction(find('kind','password').id,'input','test-secret')`)
        await wait('find("kind","password").checked')
        assert.equal(await evaluate('JSON.stringify(snapshot).includes("test-secret")'),false)
        await evaluate(`dispatchAction(find('kind','password').id,'input','demo')
            ;dispatchAction(find('kind','password').id,'enter')`)
        await wait('find("key","library") && find("text","Graph")')
        assert.equal(await evaluate('Boolean(find("key","login"))'),false)
        await evaluate('window.beforeTick=snapshot')
        await wait('!!window.countdown')
        assert.equal(await evaluate('snapshot===beforeTick'),true)
        await evaluate(`window.stale=find('text','Timeline').id;press('text','Graph')`)
        await wait('nodes().filter(n=>n.class==="neighbour").length===8')
        assert.match(await evaluate('find("class","hub").text'),/\n/)
        await evaluate(`dispatchAction(window.stale,'click');press('key','manage')`)
        await wait('find("key","account-menu")')
        assert.equal(await evaluate('Boolean(find("class","hub"))'),true)
        await evaluate('press("text","Profile")')
        await wait('find("kind","dialog") && find("kind","textinput")')
        assert.equal(await evaluate('document.querySelector("dialog").matches(":modal")'),false)
        assert.equal(await evaluate('Boolean(find("key","manage"))'),false)
        await evaluate(`dispatchAction(find('kind','textinput').id,'input','Iris Dawn');press('text','Save')`)
        await wait('find("key","manage")?.text==="ID"')
        await evaluate('press("key","restart")')
        await wait('find("class","pwq-confirm")')
        await evaluate('dispatchAction(0,"escape")')
        await wait('find("key","manage")?.text==="ID"')
        await evaluate(`
            const form=document.createElement('form')
            form.innerHTML='<input type="date"><input type="checkbox"><select><option value="a">A</option><option value="b">B</option><option value="c" disabled>C</option></select>'
            document.querySelector('#pwq-controller').append(form)
        `)
        await wait('find("kind","date")')
        await evaluate(`dispatchAction(find('kind','date').id,'input','2026-')
            ;dispatchAction(find('kind','checkbox').id,'click')
            ;dispatchAction(nodes().filter(n=>n.kind==='select').at(-1).id,'change','b')`)
        await wait('find("kind","date").value==="2026-"')
        assert.equal(await evaluate('form.checkValidity()'),false)
        assert.equal(await evaluate('find("kind","checkbox").checked'),true)
        await evaluate(`dispatchAction(find('kind','date').id,'input','2026-10-02')
            ;dispatchAction(nodes().filter(n=>n.kind==='select').at(-1).id,'change','c')`)
        await wait('find("kind","date").value==="2026-10-02"')
        assert.equal(await evaluate('form.checkValidity()'),true)
        assert.equal(await evaluate('nodes().filter(n=>n.kind==="select").at(-1).value'),'b')
        console.log('Demo login, graph, stale handles, modal editing, confirmation and forms passed')
    })
} finally {
    server.close()
}
