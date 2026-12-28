// Keep viewport behaviour local. The Rust controller owns the selected hub,
// route, zoom and visible neighbours. Dragging empty space never changes them.
export function bindViewport(port){
    let drag
    function center(){
        const hub=port.querySelector('button.hub')
        if(!hub)return
        const box=port.getBoundingClientRect(), card=hub.getBoundingClientRect()
        port.scrollBy(card.left+card.width/2-box.left-port.clientWidth/2,
            card.top+card.height/2-box.top-port.clientHeight/2)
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
        const direction={ArrowLeft:[-64,0],ArrowRight:[64,0],ArrowUp:[0,-64],ArrowDown:[0,64]}
        const move=direction[event.key]
        if(event.key==='Home')center()
        else if(Array.isArray(move))port.scrollBy(...move)
        else return
        event.preventDefault()
    })
}
