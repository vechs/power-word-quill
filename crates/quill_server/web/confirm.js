// A second dialog preserves the caller's form, validation state and focus.
// Never queue decisions against an old screen, even on repeated activation.
function confirmAction(message, tr) {
    if (document.querySelector('.pwq-confirm[open]')) return Promise.resolve(false)
    const parent = Array.from(document.querySelectorAll('dialog[open]')).at(-1)
    const dialog = document.createElement('dialog')
    dialog.className = 'pwq-confirm'
    dialog.setAttribute('aria-labelledby', 'pwq-confirm-title')
    dialog.setAttribute('aria-describedby', 'pwq-confirm-message')
    const title = document.createElement('h2'), detail = document.createElement('p')
    title.id = 'pwq-confirm-title'
    title.textContent = tr('Confirm')
    detail.id = 'pwq-confirm-message'
    detail.textContent = message
    const actions = document.createElement('div')
    const cancel = document.createElement('button'), accept = document.createElement('button')
    cancel.type = accept.type = 'button'
    cancel.autofocus = true
    cancel.textContent = tr('Cancel')
    accept.textContent = tr('Confirm')
    accept.className = 'primary'
    const dismiss = () => dialog.close()
    cancel.onclick = dismiss
    accept.onclick = () => dialog.close('yes')
    actions.append(cancel, accept)
    dialog.append(title, detail, actions)
    document.body.append(dialog)
    return new Promise(resolve => {
        parent?.addEventListener('close', dismiss)
        dialog.onclose = () => {
            parent?.removeEventListener('close', dismiss)
            dialog.remove()
            resolve(dialog.returnValue === 'yes' && (!parent || parent.open))
        }
        dialog.showModal()
    })
}
