// This module and its wasm-bindgen imports are fetched only for the Graph.
// The real, labelled buttons stay in the DOM for keyboard and fallback use.
import init, {launch_graph, graph_update, graph_clear} from './quill_graph.js'

let active, runtime, minimumWidth, started=false, failed=false
const body=document.body
const observer=new ResizeObserver(place)

function place(){
    if(!active)return
    const bounds=active.getBoundingClientRect()
    for(const [key,value] of Object.entries({x:bounds.left,y:bounds.top,w:bounds.width,h:bounds.height})){
        body.style.setProperty('--graph-'+key,value+'px')
    }
    body.classList.toggle('graph-narrow',bounds.width<minimumWidth)
}

function fallback(){
    failed=true
    body.classList.remove('graph-ready')
    body.classList.add('graph-fallback')
    observer.disconnect()
    active=null
}

globalThis.pwqGraphReady=ok=>{
    if(!ok)return fallback()
    if(!active?.isConnected || failed)return
    place()
    body.classList.add('graph-ready')
    performance.mark('pwq-graph-ready')
}

globalThis.pwqGraphPick=id=>{
    if(!active?.isConnected || failed || !body.classList.contains('graph-ready'))return
    const button=[...active.querySelectorAll('button[data-control]')].find(el=>Number(el.dataset.control)===id)
    button?.click()
}

document.addEventListener('scroll',place,true)
window.addEventListener('resize',place)

export function clear(){
    if(!active)return
    observer.disconnect()
    active=null
    body.classList.remove('graph-ready','graph-narrow')
    // Retain the runtime but let the compositor release the large backing store.
    for(const key of ['x','y','w','h'])body.style.removeProperty('--graph-'+key)
    if(started&&!failed){
        try{graph_clear()}catch{fallback()}
    }
}

export async function show(element,theme,width){
    if(failed || !element.isConnected)return
    minimumWidth=width
    active=element
    place()
    observer.observe(element)
    try{
        runtime??=init().then(()=>{
            launch_graph()
            started=true
        })
        await runtime
        if(active!==element || !element.isConnected || failed)return
        // Forward only the current authorised labels and ephemeral handles.
        const cards=[...element.querySelectorAll('button[data-tile]')].map(button=>({
            id:Number(button.dataset.control),
            title:button.querySelector('.title').textContent,
            category:button.querySelector('.category')?.textContent||'',
            origin:button.querySelector('.origin')?.textContent||'PWQ'
        }))
        graph_update(JSON.stringify(cards),element.dataset.geometry,['dark','light','contrast'].indexOf(theme))
    }catch{fallback()}
}
