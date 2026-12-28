// The Rust view supplies the actual buttons and the caller handles actions.
// Moving this single subtree keeps names, hit testing and tab order native.
// GPUI retains its own graphics context for the rest of the workspace.
export function mountNavigation(host, rows) {
    const nav = document.createElement('nav')
    nav.append(...rows)
    host.append(nav)
    host.dataset.mode = 'html'

    let release
    function dispose() {
        release?.()
        nav.remove()
        delete host.dataset.mode
    }
    dispose.update = next => nav.replaceChildren(...next)

    const canvas = document.createElement('canvas')
    if (typeof canvas.requestPaint !== 'function' || typeof ResizeObserver !== 'function'
        || matchMedia('(forced-colors: active)').matches) return dispose
    canvas.setAttribute('content', 'drawable')
    const ctx = canvas.getContext('2d')
    if (typeof ctx?.drawElementImage !== 'function') return dispose

    // Size the backing store independently of CSS. A monitor change may
    // change DPR without resizing the navigation's CSS box.
    const resize = new ResizeObserver(fit)
    let resolution, deadline
    function fit() {
        if (!release) return
        const {width, height} = nav.getBoundingClientRect()
        const scale = devicePixelRatio
        const w = Math.round(width * scale), h = Math.round(height * scale)
        if (!w || !h) return
        if (w > 16384 || h > 16384 || w * h > 16_777_216) return fallback()
        if (!resolution?.matches) {
            resolution = matchMedia('(resolution: ' + scale + 'dppx)')
            resolution.addEventListener('change', fit, {once:true})
        }
        canvas.style.height = height + 'px'
        if (canvas.width === w && canvas.height === h) return
        canvas.width = w
        canvas.height = h
        try { canvas.requestPaint() } catch { fallback() }
    }

    function paint() {
        try {
            ctx.clearRect(0, 0, canvas.width, canvas.height)
            ctx.drawElementImage(nav, 0, 0)
            clearTimeout(deadline)
            if (host.dataset.mode !== 'canvas') host.dataset.mode = 'canvas'
        } catch { fallback() }
    }
    function fallback() {
        if (!release) return
        const focused = document.activeElement
        const restore = nav.contains(focused)
        host.insertBefore(nav, canvas)
        release()
        host.dataset.mode = 'html'
        if (restore) focused.focus({preventScroll:true})
    }

    release = () => {
        release = null
        clearTimeout(deadline)
        resize.disconnect()
        resolution?.removeEventListener('change', fit)
        canvas.removeEventListener('paint', paint)
        canvas.removeEventListener('contextlost', fallback)
        nav.removeAttribute('drawable')
        canvas.remove()
    }
    canvas.addEventListener('paint', paint)
    canvas.addEventListener('contextlost', fallback)
    nav.setAttribute('drawable', '')
    host.append(canvas)
    canvas.append(nav)
    // A partially supported API can accept the request but never paint.
    deadline = setTimeout(fallback, 1500)
    resize.observe(nav)
    fit()
    return dispose
}
