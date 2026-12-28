// Adapter for the browser controllers. The GPUI view receives display data and
// opaque control handles, never a URL, session token or an executable callback.
const host = document.getElementById('pwq-controller')
const dialogSelector = '#pwq-controller dialog, body > dialog'
const owns = node => host.contains(node) || !!node.closest?.(dialogSelector)
const modal = () => [...document.querySelectorAll(dialogSelector)].filter(d => d.open).at(-1)
let focusTarget, schedule = () => {}
function requestFocus(node) {
    focusTarget = node
    schedule()
}

if (host) {
    // Modal dialogs in the top layer would make the GPUI canvas inert. Keep
    // the controllers' native close/submit semantics and render the top sheet
    // exclusively. Dialogs outside this prototype use normal browser behaviour.
    const showModal = HTMLDialogElement.prototype.showModal
    HTMLDialogElement.prototype.showModal = function () {
        if (!owns(this)) return showModal.call(this)
        this.returnValue = ''
        this.show()
    }
    const scroll = Element.prototype.scrollIntoView
    Element.prototype.scrollIntoView = function (...args) {
        if (owns(this)) return requestFocus(this)
        return scroll.apply(this, args)
    }
    const focus = HTMLElement.prototype.focus
    HTMLElement.prototype.focus = function (...args) {
        if (owns(this)) return requestFocus(this)
        return focus.apply(this, args)
    }
    // Canvas pointer events do not identify a particular control. Route outside
    // clicks through the actual button below, after GPUI hit testing.
    for (const event of ['pointerdown','focusin']) {
        document.body.addEventListener(event, e => {
            if (!owns(e.target) && !document.getElementById('account-menu')?.hidden)
                e.stopPropagation()
        })
    }
}

const images = new WeakMap()
function imageData(element) {
    const src = element.getAttribute('src') || ''
    if (src.startsWith('data:image/png;base64,')) return src
    if (!['/demo/chart.png', '/demo/beacon.png'].includes(src)) return ''
    if (!element.complete || !element.naturalWidth) return ''
    if (images.get(element)?.src === src) return images.get(element).data
    const canvas = document.createElement('canvas')
    canvas.width = element.naturalWidth
    canvas.height = element.naturalHeight
    canvas.getContext('2d').drawImage(element, 0, 0)
    const data = canvas.toDataURL()
    images.set(element, {src, data})
    return data
}

// A browser discards incomplete date and number strings on assignment. Keep
// the draft visible in Kit until the field is complete, and prevent a partial
// optional date from being submitted as a deliberate blank.
const partial = new WeakMap()
const sanitised = new Set(['date','datetime-local','time','month','week','number'])
function updateValue(element, value) {
    element.value = value
    if (!sanitised.has(element.type)) return
    if (value && !element.value) {
        partial.set(element, value)
        element.setCustomValidity('Enter a valid ' + element.type + ' value.')
    } else if (partial.delete(element)) element.setCustomValidity('')
}

function describeField(node, element) {
    const {localName, type, value, checked, readOnly, multiple, placeholder} = element
    node.kind = localName === 'input' ? (type === 'text' ? 'textinput' : type) : localName
    if (placeholder) node.hint = placeholder
    if (readOnly) node.readonly = true
    if (multiple) node.multiple = true
    if (type === 'password') {
        // A controller reset must clear the masked field in GPUI. Never echo
        // the secret as part of the page snapshot.
        if (value) node.checked = true
    } else if (type === 'checkbox' || type === 'radio') {
        if (checked) node.checked = true
    } else if (type === 'file') {
        node.text = element.files[0]?.name || node.hint || 'Choose file'
    } else if (value) node.value = value
    else if (partial.has(element)) node.value = partial.get(element)
    for (const key of ['min','max','step']) if (element[key]) node[key] = element[key]
    if (localName === 'select') {
        node.options = Array.from(element.options, option => ({
            label: option.label, value: option.value,
            disabled: option.matches(':disabled'), selected: option.selected,
        }))
    }
    if (localName === 'textarea') {
        node.start = element.selectionStart
        node.end = element.selectionEnd
    }
    if (localName === 'textarea' && element.onkeydown) {
        const chord = element.form?.querySelector('.comment-actions select:last-of-type')
        if (chord) {
            node.submit = true
            node.shift = chord.selectedIndex === 1
        }
    }
}

function visible(element) {
    if (element.hidden || element.getAttribute('aria-hidden') === 'true') return false
    switch (element.localName) {
        case 'script': case 'noscript': case 'style': case 'svg': case 'audio': return false
        case 'dialog': return element.open
        case 'input': return element.type !== 'hidden'
        case 'canvas': return !!element.closest('.login-qr')
    }
    return !element.matches('#problem:empty, #library:has(.notebook-screen:not(.show-campaigns)) nav, .note-preview:not([hidden]) ~ .note-fields, #draft:has(.note-preview:not([hidden])) .primary')
}

function displayTree(identity, targets) {
    const top = modal()
    function project(element) {
        if (element.nodeType === Node.TEXT_NODE) {
            if (!element.data.trim()) return
            return {kind:'text',id:identity(element),text:element.data}
        }
        if (element.nodeType !== Node.ELEMENT_NODE || !visible(element)) return
        const id = identity(element)
        targets.set(id, element)
        // Distinguish a <time> label from an <input type="time"> editor.
        const node = {kind:element.localName==='time'?'timestamp':element.localName, id}
        if (element.id) node.key = element.id
        if (element.className) node.class = element.className
        const hint = element.title || element.getAttribute('aria-label')
        if (hint) node.hint = hint
        if (element.matches(':disabled,[aria-disabled=true]')) node.disabled = true
        if (element.matches('[aria-pressed=true],[aria-expanded=true],[aria-selected=true]')) node.checked = true
        if (element === focusTarget) node.focused = true
        if (element.matches('input,textarea,select')) {
            describeField(node, element)
        } else if (element.matches('button,a,summary')) {
            node.kind = 'button'
            // Keep titles separate from secondary text on graph and list cards.
            node.text = Array.from(element.childNodes)
                .filter(child => child.nodeType === Node.TEXT_NODE ||
                    (child.nodeType === Node.ELEMENT_NODE && visible(child)))
                .map(child => child.textContent.trim()).filter(Boolean).join('\n') || hint || ''
            if (element.dataset.glyph) node.glyph = element.dataset.glyph
            if (element.localName === 'summary') node.checked = !!element.parentElement.open
            const image = element.querySelector('img')
            if (image && element.closest('figure.cover')) {
                node.kind = 'img'
                node.value = imageData(image)
                node.text = image.alt
            }
        } else if (element.localName === 'img') {
            node.text = element.alt
            node.value = imageData(element)
        } else if (element.localName === 'canvas') {
            node.kind = 'img'
            node.value = element.toDataURL()
        } else if (element.localName === 'progress') {
            node.text = element.value + ' / ' + element.max
        } else {
            const children = element.localName === 'details' && !element.open
                ? element.querySelectorAll(':scope > summary') : element.childNodes
            const visible = Array.from(children, project).filter(Boolean)
            if (visible.length === 1 && visible[0].kind === 'text') node.text = visible[0].text
            else if (visible.length) node.children = visible
        }
        return node
    }
    const children = Array.from(top ? [top] : host.children, project).filter(Boolean)
    const root = {id:identity(host), kind:'root', children}
    if (focusTarget && targets.has(identity(focusTarget))) root.focus = identity(focusTarget)
    focusTarget = null
    return root
}

function cancel() {
    const dialog = modal()
    if (dialog) {
        // Honour dirty draft confirmation and any other controller veto.
        if (dialog.dispatchEvent(new Event('cancel',{cancelable:true}))) dialog.close()
    } else {
        const menu = document.getElementById('account-menu')
        if (menu && !menu.hidden) menu.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))
    }
}

function notify(element, name) {
    element.dispatchEvent(new Event(name, {bubbles:true}))
}

function perform(element, action, value) {
    if (action === 'click') {
        if (element.matches('button,a,summary,input[type=checkbox],input[type=radio],input[type=file]')) {
            element.dispatchEvent(new PointerEvent('pointerdown', {bubbles:true}))
            element.click()
        }
        return
    }
    if (!element.matches('input,select,textarea')) return
    if (action === 'focus') {
        element.dispatchEvent(new FocusEvent('focusin', {bubbles:true}))
        return
    }
    if (action === 'selection' && element.localName === 'textarea') {
        if (/^[0-9]+,[0-9]+$/.test(value)) {
            const [start,end] = value.split(',').map(Number)
            if (start <= end && end <= element.value.length) element.setSelectionRange(start,end)
        }
        return
    }
    if (element.readOnly) return
    if (action === 'enter' || action === 'shift-enter') {
        const event = new KeyboardEvent('keydown', {
            key:'Enter', bubbles:true, cancelable:true, shiftKey:action === 'shift-enter',
        })
        if (element.dispatchEvent(event) && element.localName === 'input') {
            // Clicking the default submitter honours form validation, the exact
            // requested action, and the disabled state of an in-flight submit.
            element.form?.querySelector('button[type=submit],button:not([type])')?.click()
        }
    } else if (['bold','italic','preview'].includes(action) && element.localName === 'textarea') {
        const key = {bold:'b',italic:'i',preview:'Enter'}[action]
        element.dispatchEvent(new KeyboardEvent('keydown',{key,ctrlKey:true,bubbles:true,cancelable:true}))
    } else if (element.localName === 'select' && action === 'change') {
        const option = Array.from(element.options).find(o => o.value === value)
        if (!option || option.matches(':disabled')) return
        option.selected = !element.multiple || !option.selected
        notify(element, 'input')
        notify(element, 'change')
    } else if (action === 'input' || action === 'change') {
        if (element.matches('select,[type=file],[type=radio],[type=checkbox]')) return
        updateValue(element,value)
        notify(element,'input')
        if (action === 'change' || ['date','datetime-local','range'].includes(element.type))
            notify(element,'change')
    }
}

// One observer for a page's lifetime. Only model changes cross the WASM boundary,
// never a canvas resize or the hidden IME controls GPUI manages beside it.
export function connectPortal(publish, tick) {
    if (!host) throw new Error('Missing PWQ controller')
    const ids = new WeakMap()
    let serial = 0
    function identity(element) {
        if (!ids.has(element)) ids.set(element, ++serial)
        return ids.get(element)
    }
    let targets, previous, pending = false
    function flush() {
        pending = false
        targets = new Map()
        const tree = JSON.stringify(displayTree(identity, targets))
        if (tree !== previous) {
            previous = tree
            publish(tree)
        }
    }
    schedule = () => {
        if (pending) return
        pending = true
        requestAnimationFrame(flush)
    }
    const observer = new MutationObserver(changes => {
        // The demo clock ticks even with a long transcript or an illustrated
        // notebook open. Keep the countdown off the full snapshot path.
        const clock = tick && document.getElementById('clock')
        let elapsed = false
        const redraw = changes.some(({target,addedNodes,removedNodes}) => {
            if (clock && target === clock && !target.hidden) {
                elapsed = true
                return false
            }
            if (target === document.body)
                return [...addedNodes,...removedNodes].some(el => el.localName === 'dialog')
            return owns(target.parentElement || target) || owns(target)
        })
        if (redraw) schedule()
        else if (elapsed && !pending && !modal()) tick(clock.textContent)
    })
    observer.observe(document.body,{attributes:true,childList:true,subtree:true,characterData:true})
    for (const name of ['input','change','reset','load']) {
        document.addEventListener(name, e => { if (owns(e.target)) schedule() }, true)
    }
    document.addEventListener('reset', e => {
        if (!owns(e.target)) return
        for (const field of e.target.elements) if (partial.delete(field)) field.setCustomValidity('')
    }, true)
    // Native validity bubbles cannot be anchored to offscreen controls.
    document.addEventListener('invalid', e => {
        if (!owns(e.target)) return
        e.preventDefault()
        const error = document.getElementById(modal() ? 'problem' : 'notice')
        if (error) {
            error.textContent = e.target.validationMessage
            error.hidden = false
        }
        if (!focusTarget) requestFocus(e.target)
    }, true)
    document.addEventListener('keydown', event => {
        if (event.key !== 'Escape' || event.isComposing || event.defaultPrevented) return
        if (modal() || document.getElementById('account-menu')?.hidden === false) {
            event.preventDefault()
            cancel()
        }
    })
    flush()
    return (id, action, value = '') => {
        if (action === 'escape') return cancel()
        const element = targets.get(id)
        if (!element?.isConnected || element.closest('[hidden], [aria-hidden=true]') ||
            element.matches(':disabled,[aria-disabled=true]')) return
        // A dialog may have opened before its new frame has been presented.
        if ((element.closest('dialog') ?? undefined) !== modal()) return
        perform(element,action,value)
        if (action !== 'selection' && action !== 'focus') schedule()
    }
}
