// Only suggest values at the end of an unquoted term. Rust owns parsing and
// matching, including syntax errors, operators, escaping and legacy IN.
export function term(input) {
    if (input.trim() === "?") return {field:"?", start:0, value:""}
    let start = 0, group, quoted = false
    for (let i = 0; i < input.length; i++) {
        const c = input[i]
        if (quoted && c === "\\") i++
        else if (c === '"') quoted = !quoted
        else if (!quoted && /[\s()]/.test(c)) {
            if (c === "(") group = /^-*([a-z]+):$/i.exec(input.slice(start, i))?.[1]
            if (c === ")") group = undefined
            start = i + 1
        }
    }
    const last = input.slice(start)
    if (quoted || last.includes('"')) return
    if (group) return {field:group.toLowerCase(), start, value:last, group:true}
    const match = /^-*([a-z]+):(.*)$/i.exec(last)
    if (match) return {field:match[1].toLowerCase(), start:input.length - match[2].length, value:match[2]}
}

export function complete(input, part, value) {
    return input.slice(0, part.start) + value + (part.group ? " " : "")
}

const fixed = {
    speaker:["@speakers","@gm","*"], actor:["@roster","@actors","*"],
    is:["reviewed","unreviewed","flagged"], has:["highlight","actor","tag","reference"],
    source:["microphone","speaker"], confidence:["<0.65","<0.8",">=0.9"]
}

export function options(part, values) {
    const field = part.field
    const prefix = part.value.toLowerCase()
    const items = (fixed[field] ?? []).map(value => ({value}))
    if (field === "?") {
        for (const key of values) items.push({value:key + ":"})
    } else if (field === "colour" || field === "color") {
        items.push({value:"theme"})
        for (const [i, colour] of values.entries()) {
            const n = String(i + 1)
            items.push({value:/^\d/.test(prefix) ? n : colour, label:n + " · " + colour})
        }
    } else if (field === "tag") {
        for (const value of values) items.push({value})
    } else if (field === "before" || field === "after") {
        const date = new Date()
        date.setMinutes(date.getMinutes() - date.getTimezoneOffset())
        items.push({value:date.toISOString().slice(0,10)})
    } else {
        for (const label of values) items.push({value:JSON.stringify(label), label})
    }
    return items.filter(item => item.value.toLowerCase().startsWith(prefix)
        || item.label?.toLowerCase().startsWith(prefix))
}

// Metadata is shared by completions and queries, including simultaneous
// requests. A failed request may be retried without reloading an edited copy.
export function searchData(hosted, ready, attach) {
    const requests = new Map()
    return function load(flags) {
        if (!hosted) return Promise.resolve()
        if (!requests.has(flags)) {
            const request = (async () => {
                const response = await fetch(flags ? "./flags.json" : "./search.json")
                if (!response.ok) throw Error()
                const text = await response.text()
                if (!await ready) throw Error()
                attach(text, flags)
            })().catch(error => {
                requests.delete(flags)
                throw error
            })
            requests.set(flags, request)
        }
        return requests.get(flags)
    }
}

export function bindFind({input, menu, plan, values, load, apply, report, jump}) {
    let timer, revision = 0, popup = 0, selected = -1, items = [], part
    function close() {
        ++popup
        selected = -1
        items = []
        menu.hidden = true
        menu.replaceChildren()
        input.setAttribute("aria-expanded", "false")
        input.removeAttribute("aria-activedescendant")
    }
    function choose(index) {
        const finished = part.field !== "?" && !part.group
        input.value = complete(input.value, part, items[index].value)
        input.focus()
        changed()
        if (finished) void submit()
    }
    async function suggest() {
        close()
        if (document.activeElement !== input || input.selectionStart !== input.value.length) return
        part = term(input.value)
        if (!part) return
        const ticket = popup
        if (["chapter","scene","reference"].includes(part.field)) {
            try { await load(false) } catch { return }
            if (ticket !== popup) return
        }
        items = options(part, values(part.field))
        if (!items.length) return
        for (const [index, item] of items.entries()) {
            const option = document.createElement("div")
            option.id = "choice-" + index
            option.setAttribute("role", "option")
            option.setAttribute("aria-selected", "false")
            option.textContent = item.label ?? item.value
            option.onmousedown = event => event.preventDefault()
            option.onclick = () => choose(index)
            menu.append(option)
        }
        menu.hidden = false
        menu.scrollTop = 0
        input.setAttribute("aria-expanded", "true")
    }
    async function submit(explicit = true, direction = 0) {
        clearTimeout(timer)
        const inputText = input.value.trim()
        if (inputText === "?") return
        if (!explicit && items.length && !items.some(item =>
            (item.label || item.value).toLowerCase() === part.value.toLowerCase()
            || item.value.toLowerCase() === part.value.toLowerCase())) return
        if (explicit) close()
        const ticket = ++revision
        const {error, annotations, flags} = plan(inputText)
        if (error) {
            if (explicit || error.startsWith("Open this session")) report(error)
            return
        }
        try {
            if (annotations || flags) {
                report("Searching…")
                await Promise.all([annotations && load(false), flags && load(true)])
            }
            if (ticket !== revision) return
            apply(inputText)
            report("")
            if (direction && inputText) jump(direction)
        } catch {
            if (ticket === revision) report("Search unavailable")
        }
    }
    function cancel() {
        ++revision
        clearTimeout(timer)
        close()
        report("")
    }
    function changed() {
        cancel()
        void suggest()
        if (input.value === "") void submit()
        else timer = setTimeout(() => submit(false), 350)
    }
    input.oninput = e => { if (!e?.isComposing) changed() }
    input.oncompositionstart = cancel
    input.oncompositionend = changed
    input.onblur = close
    input.onclick = suggest
    input.onkeydown = e => {
        if (e.isComposing || e.keyCode === 229) return
        if (e.key === "Escape") {
            e.preventDefault()
            if (!menu.hidden) close()
            else {
                input.value = ""
                changed()
            }
        } else if (e.key === "Enter") {
            e.preventDefault()
            if (selected >= 0 || (input.value.trim() === "?" && items.length)) choose(Math.max(0, selected))
            else void submit(true, e.shiftKey ? -1 : 1)
        } else if ((e.key === "ArrowUp" || e.key === "ArrowDown") && items.length) {
            e.preventDefault()
            if (selected >= 0) menu.children[selected].setAttribute("aria-selected", "false")
            selected = e.key === "ArrowDown" ? (selected + 1) % items.length :
                selected <= 0 ? items.length - 1 : selected - 1
            const current = menu.children[selected]
            current.setAttribute("aria-selected", "true")
            input.setAttribute("aria-activedescendant", current.id)
            current.scrollIntoView({block:"nearest"})
        } else if (["ArrowLeft","ArrowRight","Home","End"].includes(e.key)) close()
    }
    return cancel
}
