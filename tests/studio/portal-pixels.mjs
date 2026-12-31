// Compare the two native screenshots inside the same browser, using its PNG decoder.
// A pixel-perfect diff mainly measures font rasterisation. Count the shared surface
// colours and legible foreground pixels in a 10 × 10 grid instead. Each cell covers
// roughly one transcript line group or one Knowledge card at 1360 × 850.
import {readFile} from 'node:fs/promises'

async function measure(png, colours, top) {
    const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0))
    const image = await createImageBitmap(new Blob([bytes], {type:'image/png'}))
    // Compare the workspace viewport only. Native title bars and the account
    // header have different heights. Sample the same logical pixels at 1x or 2x.
    const cropped=top!=null
    const {width,height} = cropped ? {width:1360,height:684} : image
    const ctx = new OffscreenCanvas(width,height).getContext('2d')
    if(cropped){
        const scale=image.width/width
        if(![1,2].includes(scale) || top<0 || (height+top)*scale>image.height)
            throw Error('Invalid workspace viewport at '+top+' in '+image.width+'x'+image.height)
        ctx.imageSmoothingEnabled=false
        ctx.drawImage(image,0,top*scale,image.width,height*scale,0,0,width,height)
    }else ctx.drawImage(image,0,0)
    image.close()
    const pixels = ctx.getImageData(0,0,width,height).data
    const cells = () => Array(100).fill(0)
    const panel = cells(), paper = cells(), accent = cells(), ink = cells(), sidebar = cells()
    const coloursByRGB = new Map([
        [colours.paper,paper], [colours.panel,panel], [colours.sidebar,sidebar]
    ])
    // Chrome and Firefox can agree on a gold letter but disagree on how
    // many pixels are completely opaque. Include pixels above half coverage
    // close to the segment from a dark surface to the theme's accent.
    const channels = rgb => [rgb>>16, (rgb>>8)&255, rgb&255]
    // Native GPU compositing can round a panel down by one 8-bit step.
    // Include adjacent shades, without merging different surface tokens.
    if(cropped)for(const [key,surface] of [...coloursByRGB]){
        for(const r of [-1,0,1])for(const g of [-1,0,1])for(const b of [-1,0,1])
            coloursByRGB.set(key+r*65536+g*256+b,surface)
    }
    const [r,g,b] = channels(colours.panel)
    const [dr,dg,db] = channels(colours.die).map((v,i)=>v-channels(colours.panel)[i])
    let blankRows=0, longestGap=0
    for(let y=0, i=0; y<height; y++){
        const row = Math.floor(10*y/height)*10
        let blank=true
        for(let x=0;x<width;x++,i+=4){
            const cell = row + Math.floor(10*x/width)
            const rgb = (pixels[i]<<16) | (pixels[i+1]<<8) | pixels[i+2]
            const surface = coloursByRGB.get(rgb)
            if(surface)surface[cell]++
            if(surface!==paper)blank=false
            const alpha = (pixels[i]-r)/dr
            if(alpha>=0.5 && Math.abs(pixels[i+1]-g-alpha*dg)<15 && Math.abs(pixels[i+2]-b-alpha*db)<15)
                accent[cell]++
            // Include antialiased lettering, marks and glyphs on Original Gold.
            if(pixels[i]+pixels[i+1]+pixels[i+2] >= 450)ink[cell]++
        }
        // Ignore the header and footer when checking for missing paint.
        blankRows=blank && y>=height/4 && y<height*0.9 ? blankRows+1 : 0
        longestGap=Math.max(longestGap,blankRows)
    }
    return {width,height,panel,paper,sidebar,accent,ink,longestGap}
}

export async function screenshot(evaluate,path,colours,top=null){
    const png = await readFile(path,'base64')
    return evaluate('('+measure+')("'+png+'",'+JSON.stringify(colours)+','+JSON.stringify(top)+')')
}

const sum = counts => counts.reduce((total,x)=>total+x,0)
export function differences(reference, candidate){
    const result={}
    for(const metric of ['paper','panel','sidebar','ink','accent']){
        const a=reference[metric], b=candidate[metric]
        const left=sum(a), right=sum(b)
        result[metric]={
            left,right,
            // How much of the viewport changed colour?
            area: Math.abs(left-right)/(reference.width*reference.height),
            // Fraction of the colour distribution moved to a different cell.
            moved: (!left || !right) ? Number(left!==right)
                : sum(a.map((n,i)=>Math.abs(n/left-b[i]/right)))/2
        }
    }
    return result
}

// Compare each renderer on the same machine in the same browser. Surface coverage
// tolerates a rewrapped row, letter placement tolerates different font metrics.
// Accents are sparse and include 1px outlines, so allow greater variation there.
export function drift(reference,candidate){
    const problems=[]
    if(reference.width!==candidate.width || reference.height!==candidate.height)
        problems.push('screenshot dimensions')
    for(const [metric,{left,right,area,moved}] of Object.entries(differences(reference,candidate))){
        // Sessions can have its tools closed. A handful of antialiased
        // pixels on the edge of a button do not constitute a sidebar.
        if(metric==='sidebar' && !left && right<32)continue
        if(!left || !right){
            problems.push(metric+' absent')
            continue
        }
        if(metric==='ink' || metric==='accent'){
            const ratio=metric==='ink'?1.6:2.0
            if(right<left/ratio || right>left*ratio)
                problems.push(metric+' density '+(right/left).toFixed(2)+'×')
        }else if(area>0.08)problems.push(metric+' coverage '+(100*area).toFixed(1)+'%')
        // A few secondary controls can be the only panel-coloured pixels
        // on a Journal page. Check their presence and area above, but avoid
        // inferring a panel's location from less than 1% of the viewport.
        if(metric==='panel' && Math.max(left,right)<reference.width*reference.height*0.01)continue
        if(moved>({ink:0.30,accent:0.48}[metric]??0.18))
            problems.push(metric+' displaced '+(100*moved).toFixed(1)+'%')
    }
    return problems
}
