// The controller has already authorised and labelled every button. Keep the
// native controls, and draw the shared geometry behind them without a canvas.
import {graph_projection} from './quill_studio.js'

const ns='http://www.w3.org/2000/svg'
let disconnect

function path({kind,d,opacity,width,dasharray}){
    const el=document.createElementNS(ns,'path')
    el.setAttribute('class',kind)
    el.setAttribute('d',d)
    el.setAttribute('opacity',opacity)
    if(width){
        el.setAttribute('fill','none')
        el.setAttribute('stroke','currentColor')
        el.setAttribute('stroke-width',width)
        if(dasharray)el.setAttribute('stroke-dasharray',dasharray.join(' '))
    }else el.setAttribute('fill','currentColor')
    return el
}

function card(button,pos,style){
    const css=button.style
    css.setProperty('--centre-x',pos.x*100+'%')
    css.setProperty('--centre-y',pos.y*100+'%')
    css.setProperty('--card-width',pos.width*100+'%')
    css.setProperty('--card-height',pos.height+'px')
    css.setProperty('--card-radius',style.radius+'px')
    css.setProperty('--card-inset',style.padding+'px')
    css.setProperty('--card-border',style.border_blend*100+'%')
    css.setProperty('--card-accent',style.accent_blend*100+'%')
    css.setProperty('--card-size',style.title_size+'px')
    css.setProperty('--card-line',style.line_height+'px')
    css.setProperty('--card-lines',style.lines)
}

export function clear(){
    disconnect?.()
    disconnect=undefined
    document.body.classList.remove('graph-svg-ready')
}

export function show(element,minimumWidth){
    clear()
    if(!element.isConnected)return
    const buttons=[...element.querySelectorAll('button[data-tile]')]
    const scene=document.createElement('div')
    scene.className='graph-scene'
    const svg=document.createElementNS(ns,'svg')
    svg.setAttribute('aria-hidden','true')
    svg.setAttribute('class','graph-paths')
    let previousWidth,previousHeight
    function layout(){
        if(!element.isConnected || disconnect!==stop)return
        if(element.getBoundingClientRect().width<minimumWidth){
            element.classList.remove('mapped')
            document.body.classList.remove('graph-svg-ready')
            return
        }
        try{
            const first=!element.classList.contains('mapped')
            element.classList.add('mapped')
            const payload=element.dataset.geometry
            const graph=JSON.parse(payload)
            const w=Math.max(element.clientWidth,graph.width)
            const h=Math.max(element.clientHeight,graph.height)
            if(!first && previousWidth===w && previousHeight===h)return
            const [paths,styles]=JSON.parse(graph_projection(payload,w,h))
            if(styles.length!==buttons.length)throw Error('Invalid graph geometry')
            if(!scene.isConnected){
                // Avoid replacing the controls on resize or losing keyboard focus.
                const focused=document.activeElement
                buttons.forEach((button,i)=>card(button,graph.positions[i],styles[i]))
                scene.classList.toggle('compact',graph.compact)
                scene.append(svg,...buttons)
                element.replaceChildren(scene)
                if(buttons.includes(focused))focused.focus({preventScroll:true})
            }
            scene.style.width=w+'px'
            scene.style.height=h+'px'
            svg.setAttribute('viewBox','0 0 '+w+' '+h)
            svg.replaceChildren(...paths.map(path))
            previousWidth=w
            previousHeight=h
            document.body.classList.add('graph-svg-ready')
            if(first)element.dispatchEvent(new Event('graph-layout'))
        }catch{
            // Fall back to the same native buttons in document order.
            clear()
        }
    }
    const observer=new ResizeObserver(layout)
    function stop(){
        observer.disconnect()
        element.classList.remove('mapped')
        if(scene.parentNode===element)element.replaceChildren(...buttons)
    }
    disconnect=stop
    observer.observe(element)
    layout()
}
