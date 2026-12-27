// The editor is mounted on the first edit. Reading and playback don't need it.
import { edit } from "./quill_web.js"

export function createEditor(tr, names, changed, ask) {
    const fragment = document.getElementById("editor").content.cloneNode(true)
    const dialog = fragment.querySelector("dialog")
    const field = id => dialog.querySelector("#" + id)
    for (const e of dialog.querySelectorAll("[data-tr]")) e.textContent = tr(e.textContent)
    for (const [code, name] of Object.entries(names)) field("tag").add(new Option(tr(name), code))
    document.body.append(fragment)
    const input = field("text"), choices = field("choices")
    input.oninput = () => { choices.hidden = true }
    let original
    const values = () => [current, field("speaker").value, field("actor").value, input.value, field("tag").value]
    const dirty = () => dialog.open && values().some((value,index) => value !== original[index])
    const cancel = async () => {
        if (!dirty() || await ask(tr("Discard unsaved changes?"))) dialog.close()
    }
    field("cancel").onclick = cancel
    dialog.oncancel = event => { event.preventDefault(); void cancel() }
    let current
    field("edit").onsubmit = event => {
        event.preventDefault()
        if (!input.value.trim()) return input.focus()
        try {
            const change = values()
            if (edit(...change)) changed(...change)
            dialog.close()
        } catch {
            field("error").textContent = tr("Choose a session feed up to 32 MiB.")
        }
    }
    const open = (index, speaker, actor, text, tag, hint) => {
        current = index
        field("speaker").value = speaker
        field("actor").value = actor
        input.value = text
        field("tag").value = tag
        field("error").textContent = ""
        choices.replaceChildren()
        choices.hidden = !hint
        choices.onchange = null
        original = values()
        dialog.showModal()
        if (hint) {
            const {start, end, confidence, alternatives} = JSON.parse(hint)
            choices.setAttribute("aria-label", tr("Confidence"))
            choices.add(new Option(tr("Confidence") + " · " + Math.round(confidence * 100) + "% · " + text.slice(start,end)))
            for (const alternative of alternatives) choices.add(new Option(alternative))
            input.setSelectionRange(start,end)
            choices.onchange = () => {
                const replacement = choices.selectedIndex ? choices.value : text.slice(start,end)
                input.value = text.slice(0,start) + replacement + text.slice(end)
                input.setSelectionRange(start,start + replacement.length)
            }
            if (alternatives.length) choices.focus()
        }
    }
    return {open, dirty}
}
