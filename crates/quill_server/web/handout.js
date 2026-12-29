// This standalone reader never opens the account shell or reads browser storage.
(() => {
    const heading = document.querySelector('h1')
    const body = document.querySelector('.note-prose')
    let generation = 0
    function clear() {
        ++generation
        heading.textContent = 'Handout unavailable'
        body.textContent = 'Ask the GM for a current link.'
    }
    async function openHandout() {
        const code = location.hash.slice(1)
        history.replaceState(null, '', location.pathname)
        clear()
        if (!/^[a-f0-9]{64}$/.test(code)) return
        const ticket = generation
        heading.textContent = 'Opening handout…'
        body.textContent = ''
        try {
            const response = await fetch('./api/v1/public/handout', {
                method: 'POST', mode: 'same-origin', credentials: 'omit',
                redirect: 'error', cache: 'no-store', referrerPolicy: 'same-origin',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify({code}), signal: AbortSignal.timeout(15000)
            })
            if (!response.ok) throw Error()
            const data = await response.json()
            if (ticket !== generation) return
            heading.textContent = data.title
            body.textContent = data.text
        } catch {
            if (ticket === generation) clear()
        }
    }
    addEventListener('pagehide', clear)
    addEventListener('hashchange', openHandout)
    openHandout()
})()
