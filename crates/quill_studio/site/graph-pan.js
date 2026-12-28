// DOM scrolling and pointer capture stay native. Rust supplies the shortcuts
// and scroll targets for both hosts.
import {graph_key,graph_offset} from './quill_studio.js'

export function bindViewport(port){
    let drag
    function center(){
        const hub=port.querySelector('button.hub')
        if(!hub)return
        const offset=(axis,size,visible)=>graph_offset(
            parseFloat(hub.style.getPropertyValue('--centre-'+axis))/100,size-visible,visible)
        port.scrollTo(offset('x',port.scrollWidth,port.clientWidth),offset('y',port.scrollHeight,port.clientHeight))
    }
    port.addEventListener('graph-layout',center)
    port.addEventListener('pointerdown',event=>{
        if(event.pointerType!=='mouse'||event.button!==0||!event.target.classList.contains('graph-scene'))return
        if(port.scrollHeight<=port.clientHeight && port.scrollWidth<=port.clientWidth)return
        event.preventDefault()
        port.setPointerCapture(event.pointerId)
        drag={id:event.pointerId,x:event.clientX+port.scrollLeft,y:event.clientY+port.scrollTop}
        port.classList.add('panning')
    })
    port.addEventListener('pointermove',event=>{
        if(drag?.id===event.pointerId)port.scrollTo(drag.x-event.clientX,drag.y-event.clientY)
    })
    port.addEventListener('lostpointercapture',()=>{
        drag=undefined
        port.classList.remove('panning')
    })
    port.addEventListener('keydown',event=>{
        if(!port.classList.contains('mapped')||event.altKey||event.ctrlKey||event.metaKey)return
        if(event.shiftKey)return
        const move=graph_key(event.key)
        if(!move)return
        if(move.length)port.scrollBy(...move)
        else center()
        event.preventDefault()
    })
}
