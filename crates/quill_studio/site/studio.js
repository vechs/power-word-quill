import init, {launch} from './quill_studio.js'

const loading = document.getElementById('loading')
function fail() {
    loading.textContent = 'Could not open this preview. Check WebGPU availability and reload the page.'
}
let memory
globalThis.studio_open = ok => { if (!ok) fail() }
// Report frame state for the development benchmark without exposing document content.
globalThis.studio_frame = (tab, count, neighbours, editing, theme) => {
    loading.remove()
    Object.assign(document.body.dataset, {tab, count, neighbours, editing, theme, linear:memory.buffer.byteLength})
}

try {
    // No arbitrary hosts, credentials or authenticated API routes in the experiment.
    const demo = new URLSearchParams(location.search).get('source') === 'demo'
    const source = demo ? fetch('./demo/api/v1/native/snapshot', {
        method:'POST', headers:{'Content-Type':'application/json'}, credentials:'omit',
        redirect:'error', body:JSON.stringify({username:'demo',password:'demo'})
    }) : fetch('./lantern-coast.json')
    const [wasm, snapshot] = await Promise.all([init(), source.then(response => {
        if (!response.ok) throw Error('Missing sample')
        return response.text()
    })])
    memory = wasm.memory
    launch(snapshot, demo)
} catch {
    fail()
}
