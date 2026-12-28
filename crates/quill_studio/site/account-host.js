// Browser-only primitives. Routing, review and authorization state live in Rust.
const invite = 'pwq.invite', proof = 'pwq.browser-proof'
export function accountBoot() {
    const fragment = location.hash
    const signin = fragment.startsWith('#signin=') ? fragment.slice(8) : ''
    if (fragment.startsWith('#invite=') || signin) {
        history.replaceState(null,'',location.pathname)
        if (!signin) {
            const code = fragment.slice(8)
            if (/^[0-9a-f]{64}$/.test(code)) sessionStorage.setItem(invite,code)
            else sessionStorage.removeItem(invite)
        }
    }
    const verifier = signin && sessionStorage.getItem(proof)
    if (signin) sessionStorage.removeItem(proof)
    return {mic:fragment.startsWith('#mic=')?fragment.slice(5):null,signin,verifier,invite:sessionStorage.getItem(invite),account:fragment==='#account',
        qr:!!sessionStorage.getItem('pwq.qr'),secure:!!crypto.subtle}
}

export async function accountEffect(effect,send) {
    switch(effect.kind) {
        case 'a:invite':
            if (effect.code) sessionStorage.setItem(invite,effect.code)
            else sessionStorage.removeItem(invite)
            break
        case 'a:qr-flag':
            if (effect.qr) sessionStorage.setItem('pwq.qr','1')
            else sessionStorage.removeItem('pwq.qr')
            break
        case 'a:proof': {
            const encode = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes))).replaceAll('+','-').replaceAll('/','_').replaceAll('=','')
            const verifier = encode(crypto.getRandomValues(new Uint8Array(32)))
            const challenge = encode(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(verifier)))
            send('a:proof',JSON.stringify({verifier,challenge,attempt:effect.attempt}))
            break
        }
        case 'a:redirect': {
            const url = new URL(effect.url,location.origin)
            if (url.protocol !== 'https:' && url.origin !== location.origin) throw Error('Invalid sign-in location.')
            if (effect.verifier) sessionStorage.setItem(proof,effect.verifier)
            location.assign(url.href)
            break
        }
        case 'a:qr': {
            const {width,pixels,id} = effect
            if (!Number.isInteger(width)||width<1||width>177||pixels.length!==width*width) throw Error('Invalid sign-in image.')
            const canvas = new OffscreenCanvas((width+8)*6,(width+8)*6)
            const ctx = canvas.getContext('2d')
            ctx.fillStyle='#fff'
            ctx.fillRect(0,0,canvas.width,canvas.height)
            ctx.fillStyle='#000'
            for(let i=0;i<pixels.length;i++)if(pixels[i]==='1')ctx.fillRect((i%width+4)*6,(Math.floor(i/width)+4)*6,6,6)
            const image = new FileReader()
            image.onload = () => send('a:image:'+id,image.result)
            image.readAsDataURL(await canvas.convertToBlob())
            break
        }
        case 'a:poll':
            setTimeout(()=>send('a:poll',effect.id),2000)
            break
        case 'a:copy':
            await navigator.clipboard.writeText(effect.value)
            send('a:copied','')
            break
    }
}
