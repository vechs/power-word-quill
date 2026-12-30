import init, {
    reader_colours, open_session, begin_session, append_session, total_rows, attach_confidence, filter, save_copy,
    search_plan, search_values, attach_search, jump_result
} from "./quill_web.js"
import { bindFind, searchData } from "./find.js"
import { snapshot, preview } from "./snapshot.js"

const byId = id => document.getElementById(id)
const session = byId("session"), recording = byId("recording"), player = byId("player")
const find = byId("find"), tags = byId("filter"), confidence = byId("confidence")
const download = byId("download")
const supported = ["en", "de", "fr", "es", "ja", "ko", "zh-CN"]
const lang = navigator.language.split("-")[0]
const locale = lang === "zh" ? "zh-CN" : supported.includes(lang) ? lang : "en"
const server = location.pathname.endsWith("/editor/") && new URLSearchParams(location.search).has("workspace")
const hosted = !server && document.documentElement.hasAttribute("data-hosted")
let remote, pausedReview, saving = false
const publish = byId("publish"), proposals = byId("proposals"), reload = byId("reload")
// Fetch the first page in parallel with locale and renderer startup.
const data = hosted && snapshot().catch(() => null)
const frame = () => new Promise(resolve => {
    // Frame callbacks may be suspended when the tab loses focus.
    if (document.hidden) return setTimeout(resolve, 0)
    const timer = setTimeout(resolve, 100)
    requestAnimationFrame(() => requestAnimationFrame(() => {
        clearTimeout(timer)
        resolve()
    }))
})
const compiled = hosted && typeof WebAssembly.compileStreaming === "function"
    ? WebAssembly.compileStreaming(fetch("./quill_web_bg.wasm")).catch(() => null)
    : null
const words = await fetch("./locales/" + locale + ".json").then(r => r.json()).catch(() => ({}))
const tr = key => words[key] || key
const ask = message => confirmAction(message,tr)
const container = player.parentElement
container.append(playbackBar(player,tr))
const status = key => { byId("status").textContent = key ? tr(key) : "" }
document.documentElement.lang = locale
const mode = byId("mode")
mode.textContent = server ? tr("Server editor") : hosted ? tr("Desktop share") : tr("Local JSONL")
mode.title = server ? tr("Only Save to server publishes your edits.") : tr("Edits stay in this tab until you save a copy.")
mode.setAttribute("aria-description", mode.title)
document.title = mode.textContent + " · Power Word Quill"
for (const e of document.querySelectorAll("[data-tr]")) e.textContent = tr(e.textContent)
find.placeholder = tr("Search dialogue, speakers or references") + "  ·  ?"
find.setAttribute("aria-label", find.placeholder)
tags.setAttribute("aria-label", tr("Classification"))
// Connectivity is advisory. LAN servers may still be reachable when the
// operating system has no internet access. Never replay writes on reconnect.
if (server || hosted) {
    const update = () => { byId("offline").hidden = navigator.onLine !== false }
    window.addEventListener("offline",update)
    window.addEventListener("online",update)
    update()
}
const names = {ic:"In Character",ooc:"Out of Character",narration:"Narration",rules:"Rules",table:"Table Talk",unclassified:"Unclassified"}
for (const [code, name] of Object.entries(names)) tags.add(new Option(tr(name), code))

let total, dirty = false, loading = hosted
let tracks = [], activeTrack, seek = 0
const trackPicker = byId("track")
trackPicker.setAttribute("aria-label", tr("Recording"))
const showCount = matches => { byId("count").value = matches + " / " + total }
let applied = "", position = -1, ready
const complete = new Promise(resolve => { ready = resolve })
const readable = byId("readable")
let textView
readable.onchange = async () => {
    readable.disabled = true
    try {
        textView ??= (await import("./text.js")).createTextView(tr,names,index=>{
            position = jump_result(index,0)
        })
        textView.toggle(readable.checked,position)
    } catch {
        readable.checked = false
        textView?.toggle(false,-1)
        status("Could not load the editor. Check the server and try again.")
    } finally { readable.disabled = false }
}
const refresh = (reset = true, edited) => {
    position = -1
    showCount(filter(applied, tags.value, confidence.checked))
    textView?.refresh(reset,edited)
}
const resetFind = bindFind({
    input: find, menu: byId("matches"),
    plan: text => JSON.parse(search_plan(text, hosted)),
    values: field => JSON.parse(search_values(field)),
    load: searchData(hosted, complete, attach_search),
    apply(text) {
        if (text === applied) return
        applied = text
        refresh()
    },
    report(key) {
        const message = byId("search-status")
        message.textContent = key ? tr(key) : ""
        message.hidden = !key
        find.setAttribute("aria-invalid", String(Boolean(key && key !== "Searching…")))
    },
    jump(direction) {
        position = jump_result(position, direction)
        textView?.jump(position)
    }
})
const loadError = "Open a complete Power Word Quill session JSONL file."
const shareError = "Could not open the shared session. Check Power Word Quill and try again."
const audioError = "Choose a matching audio file to play this entry."
const unloadAudio = () => {
    ++seek
    activeTrack = undefined
    player.pause()
    if (player.src.startsWith("blob:")) URL.revokeObjectURL(player.src)
    player.removeAttribute("src")
    player.load()
    player.hidden = true
}
const loadTrack = track => {
    if (activeTrack === track) return
    unloadAudio()
    player.src = "./audio/" + track + ".wav"
    player.hidden = false
    activeTrack = track
}
trackPicker.onchange = unloadAudio
const unavailable = "No audio recording is available for this entry."
window.pwq_play = async (ms, external, position) => {
    if (server) {
        if (!remote || external) return status(unavailable)
        const ticket = ++seek
        try {
            const url = await remote.listen(position, trackPicker.value)
            if (ticket !== seek) return
            if (url !== activeTrack || player.error) {
                unloadAudio()
                player.src = activeTrack = url
                player.hidden = false
            }
        } catch {
            if (ticket === seek) { unloadAudio(); status(unavailable) }
            return
        }
    } else if (tracks.length) {
        const track = tracks[position]
        if (!Number.isInteger(track)) return status(audioError)
        loadTrack(track)
    } else if (external) return status("This entry needs its original source recording.")
    if (!player.src || ms >= player.duration * 1000) return status(server ? unavailable : audioError)
    status("")
    player.currentTime = ms / 1000
    const current = seek
    player.play().catch(() => { if (current === seek) status(server ? unavailable : audioError) })
}

const firstPage = hosted && data.then(page => {
    if (!page) throw Error()
    const {title, audio, count, first} = page
    total = count
    tracks = audio
    byId("shared").textContent = title
    byId("shared").hidden = false
    const track = tracks.find(Number.isInteger)
    if (track !== undefined) {
        byId("attach").hidden = true
        loadTrack(track)
    } else byId("attach").disabled = false
    preview(byId("preview"), first, tracks, window.pwq_play)
    byId("splash").hidden = true
    performance.mark("pwq-first-rows")
    return page
}).catch(() => null)

async function openShare() {
    try {
        const { first, rows, title, references } = await firstPage
        showCount(begin_session(first, title, references))
        find.disabled = tags.disabled = false
        await frame()
        byId("preview").remove()
        performance.mark("pwq-searchable")
        let turn = performance.now()
        for await (const batch of rows) {
            showCount(append_session(batch))
            if (performance.now() - turn >= 8) {
                await new Promise(resolve => setTimeout(resolve, 0))
                turn = performance.now()
            }
        }
        if (total_rows() !== total) throw Error()
        loading = confidence.disabled = download.disabled = false
        if (byId("status").textContent === tr("Loading…")) status("")
        readable.disabled = false
        ready(true)
        performance.mark("pwq-ready")
    } catch {
        // Keep incomplete downloads read-only. Never save a truncated copy.
        ready(false)
        status(shareError)
    } finally {
        byId("splash").hidden = true
    }
}
function markDirty(value) {
    dirty = value
    byId("dirty").textContent = remote?.unconfirmed ? tr("Save unconfirmed") : tr("Unsaved changes")
    byId("dirty").hidden = !value
    publish.disabled = saving || !value
    proposals.disabled = saving || value
}
function holdReview(resume) {
    pausedReview = resume
    proposals.textContent = resume ? tr("Resume review") : tr("Review speech")
}
function mountRemote(next) {
    total = begin_session(next.text, next.name, false)
    holdReview(undefined)
    remote = next
    unloadAudio()
    trackPicker.hidden = true
    trackPicker.replaceChildren(new Option(tr("Auto"),""))
    next.recordings().then(items=>{
        if (remote !== next) return
        for (const {track} of items) {
            const label = track === "microphone" ? tr("Microphone") : track === "speaker" ? tr("Speaker audio") :
                track === "mixed" ? tr("Mixed recording") : track
            trackPicker.add(new Option(label, track))
        }
        trackPicker.hidden = !items.length
    }).catch(()=>{})
    confidenceRequest = undefined
    confidence.disabled = confidence.checked = false
    markDirty(next.dirty)
    refresh()
    byId("shared").textContent = next.name
    byId("shared").hidden = false
}
async function reviewChanges() {
    const {fields, resolve} = await remote.review()
    const dialog = byId("review"), list = byId("fields")
    list.replaceChildren()
    const labels = {text:"Text", tag:"Classification", speaker:"Speaker", actor:"Actor"}
    for (const field of fields) {
        const row = document.createElement("fieldset")
        const value = v => field.key === "tag" ? tr(names[v]) : v || "—"
        const title = document.createElement("legend")
        title.textContent = field.time + " · " + tr(labels[field.key])
        row.append(title)
        const original = document.createElement("p")
        original.textContent = tr("Original") + " · " + value(field.original)
        row.append(original)
        const mine = document.createElement("p")
        mine.textContent = tr("Unsaved changes") + " · " + value(field.mine)
        row.append(mine)
        if (field.keep == null) {
            const theirs = document.createElement("p")
            theirs.textContent = tr("Server copy") + " · " + (field.missing ? tr("Unavailable") : value(field.theirs))
            const choice = document.createElement("select")
            choice.required = true
            choice.setAttribute("aria-label", title.textContent)
            choice.add(new Option(tr("Conflict"), ""))
            if (!field.missing) choice.add(new Option(tr("Keep draft"), "mine"))
            choice.add(new Option(tr(field.missing ? "Discard draft" : "Server copy"), "server"))
            choice.onchange = () => { field.keep = choice.value ? choice.value === "mine" : undefined }
            row.append(theirs, choice)
        }
        list.append(row)
    }
    byId("dismiss").onclick = () => dialog.close()
    dialog.querySelector("form").onsubmit = event => {
        event.preventDefault()
        dialog.close()
        try {
            mountRemote(resolve())
            status(dirty ? "Review before sharing" : "")
        } catch { status("Unable to save. Your edits are still open. Retry or save a copy.") }
    }
    dialog.showModal()
}
async function openServer() {
    reload.disabled = loading = true
    status("Loading…")
    try {
        const {openRemote} = await import("./server.js")
        mountRemote(await openRemote(location.search, location.pathname.slice(0, -"/editor/".length)))
        find.disabled = tags.disabled = download.disabled = false
        proposals.hidden = publish.hidden = false
        readable.disabled = false
        status("")
        ready(true)
        const review = new URLSearchParams(location.hash.slice(1)).get("review")
        if (review) {
            history.replaceState(null,"",location.pathname+location.search)
            void showProposals(review)
        }
    } catch {
        status("Could not open this session. Return to the server to sign in or choose another session.")
        ready(false)
    } finally {
        reload.disabled = loading = false
        reload.title = remote ? tr("Refresh") : tr("Retry")
        reload.setAttribute("aria-label",reload.title)
        byId("splash").hidden = true
    }
}

const reviewing = () => byId("entry")?.open || byId("review").open || byId("speech")
// Only replace an untouched, idle server view. A paused recording, pending
// comparison, late edit or changed account must survive the network round trip.
if (server) {
    let checking = false
    async function changed() {
        const prior = remote, revision = editRequest
        const safe = () => !document.hidden && navigator.onLine && prior && prior === remote &&
            prior.active && revision === editRequest && !loading && !saving && !dirty &&
            !pausedReview && !reviewing() && !player.src && !confidence.checked
        if (checking || !safe()) return
        checking = true
        try {
            if (await prior.newer() && safe()) {
                const next = await prior.reload()
                if (safe()) mountRemote(next)
            }
        } catch {
            // A background read must never dismiss a draft or retry a save.
        } finally {
            checking = false
        }
    }
    setInterval(changed, 30000)
    document.addEventListener("visibilitychange", changed)
    window.addEventListener("online", changed)
}
reload.onclick = async () => {
    if (!server || loading || saving || reviewing()) return
    if (!remote) return openServer()
    ++editRequest
    reload.disabled = publish.disabled = proposals.disabled = saving = true
    status("Loading…")
    try {
        const next = await remote.reload()
        if ((!dirty && !pausedReview) || await ask(tr("Discard this draft and load the latest server copy?"))) {
            mountRemote(next)
        }
        status("")
    } catch {
        status("Could not refresh. The current draft is unchanged.")
    } finally {
        reload.disabled = saving = false
        markDirty(remote.dirty)
    }
}

proposals.onclick = () => showProposals()
async function showProposals(requested) {
    if (!server || !remote || saving || dirty || reviewing()) return
    const snapshot = remote
    try {
        const {reviewSpeech} = await import("./speech.js")
        if (remote!==snapshot || saving || dirty || reviewing()) return
        if (!remote.active) throw Error("Account changed")
        ++editRequest
        player.pause()
        ++seek
        if (pausedReview) {
            pausedReview()
            holdReview(undefined)
            status("")
            return
        }
        reviewSpeech(remote,tr,next=>{
            if (remote!==snapshot || saving || dirty) throw Error("Session changed")
            mountRemote(next)
            status("Review before sharing")
        },holdReview,requested,ask,playbackBar)
    } catch { status("Review failed. Check access and compare the latest version.") }
}
publish.onclick = async () => {
    if (saving || !remote || !dirty || reviewing()) return
    ++editRequest
    reload.disabled = publish.disabled = saving = true
    status("Saving…")
    try {
        const result = await remote.save()
        if (result === 200) {
            markDirty(false)
            status("Saved to server.")
        } else if (result === 409) {
            status("This session changed. Save a copy of your edits before reloading.")
            await reviewChanges()
        } else if (result === 412) {
            status("The recording or job changed. Save a copy and review again.")
        } else if ([401,403,404].includes(result)) {
            status("No edit access. Save a copy before returning to the server.")
        } else throw Error()
    } catch {
        status(remote.unconfirmed ? "Save unconfirmed. Retry or save a copy." :
            "Unable to save. Your edits are still open. Retry or save a copy.")
    } finally {
        reload.disabled = saving = false
        markDirty(remote.dirty)
    }
}

window.pwq_translate = tr
window.pwq_ready = ok => {
    performance.mark("pwq-renderer")
    byId("open").disabled = !ok || hosted || server
    byId("open").hidden = hosted || server
    if (server) {
        byId("library").hidden = false
        reload.hidden = !ok
        byId("attach").hidden = true
    }
    if (!ok) status("Could not start the browser renderer.")
    if (ok && server) void openServer()
    else if (ok && hosted) void openShare()
    else byId("splash").hidden = true
}

let editor, editRequest = 0
window.pwq_editor = async (...args) => {
    if (loading) return status("Loading…")
    if (saving || (server && !remote) || reviewing()) return
    if (pausedReview) return status("Finish or cancel the paused review before editing.")
    const request = ++editRequest
    try {
        const {createEditor} = await import("./editor.js")
        if (request !== editRequest || loading || saving) return
        editor ??= createEditor(tr, names, (...change) => {
            markDirty(remote ? remote.edit(...change) : true)
            if (remote) status("")
            refresh(false,change[0])
        },ask)
        editor.open(...args)
    } catch {
        status("Could not load the editor. Check the server and try again.")
    }
}
byId("open").onclick = () => session.click()
byId("attach").onclick = () => recording.click()
session.onchange = async () => {
    const file = session.files[0]
    session.value = ""
    if (!file || loading || hosted || server) return
    if (file.size > 32 * 1024 * 1024) return status("Choose a session feed up to 32 MiB.")
    if (dirty && !await ask(tr("Discard unsaved changes?"))) return
    ++editRequest
    loading = true
    byId("open").disabled = true
    try {
        const text = new TextDecoder("utf-8", {fatal:true}).decode(await file.arrayBuffer())
        total = open_session(text)
        markDirty(false)
        readable.disabled = false
        resetFind()
        applied = find.value = tags.value = ""
        unloadAudio()
        byId("attach").disabled = download.disabled = find.disabled = confidence.disabled = tags.disabled = false
        refresh()
        status("")
    } catch {
        status(loadError)
    } finally {
        byId("open").disabled = loading = false
    }
}
recording.onchange = () => {
    const file = recording.files[0]
    recording.value = ""
    if (!file) return
    unloadAudio()
    player.src = URL.createObjectURL(file)
    player.hidden = false
    status("")
}
player.onerror = () => { if (player.src) status(server ? unavailable : audioError) }

// Share one request between Confidence and Save copy. An interrupted transfer
// leaves the editable transcript intact and can be retried.
let confidenceRequest
async function loadConfidence() {
    const response = await fetch("./confidence.jsonl")
    if (!response.ok) throw Error()
    attach_confidence(await response.text())
}
async function withConfidence() {
    if (server) {
        const snapshot = remote
        confidence.disabled = true
        try {
            await (confidenceRequest ??= snapshot.confidence().then(words=>{
                if (remote !== snapshot) return
                if (!words) throw Error()
                attach_confidence(words)
            }))
            return remote === snapshot
        } catch {
            if (remote === snapshot) {
                confidenceRequest = undefined
                status("No matching word confidence for this revision.")
            }
            return false
        } finally {
            if (remote === snapshot) confidence.disabled = false
        }
    }
    if (!hosted) return true
    confidence.disabled = download.disabled = true
    status("Loading…")
    try {
        await (confidenceRequest ??= loadConfidence())
        status("")
        return true
    } catch {
        confidenceRequest = undefined
        status("Word confidence is unavailable. Reopen the session from Power Word Quill to retry.")
        return false
    } finally {
        confidence.disabled = download.disabled = false
    }
}
download.onclick = async () => {
    if (loading) return
    if (!server && !await withConfidence() && !await ask(tr("Save a copy without word confidence data?"))) return
    const a = document.createElement("a")
    a.href = URL.createObjectURL(new Blob([save_copy()], {type:"application/x-ndjson"}))
    a.download = "transcript-copy.jsonl"
    a.click()
    setTimeout(() => URL.revokeObjectURL(a.href), 60000)
    if (!server) markDirty(false)
}
confidence.onchange = async () => {
    const snapshot = remote
    if (confidence.checked && !await withConfidence() && remote === snapshot) confidence.checked = false
    refresh(false)
}
tags.onchange = () => refresh()
window.addEventListener("keydown", event => {
    if (!document.querySelector(".pwq-confirm[open]") && event.key === "f" && (event.ctrlKey || event.metaKey) && !byId("entry")?.open && !byId("review").open && !byId("speech") && !find.disabled) {
        event.preventDefault()
        find.select()
    }
})
window.addEventListener("beforeunload", event => {
    if (dirty || pausedReview || editor?.dirty()) {
        event.preventDefault()
        event.returnValue = true
    }
})
try {
    // Start streaming compilation immediately. Give the initial transcript a
    // paint opportunity before the browser's synchronous graphics setup, even
    // on software WebGL. Slow networks must never block renderer startup.
    const painted = hosted
        ? Promise.race([firstPage.then(frame), new Promise(resolve => setTimeout(resolve, 150))])
        : frame()
    const [module] = await Promise.all([compiled, painted])
    performance.mark("pwq-init")
    await init(module ? {module_or_path: module} : undefined)
    const palette = document.createElement('style')
    palette.textContent = ':root{' + reader_colours() + '}'
    document.head.append(palette)
} catch {
    byId("splash").hidden = true
    status("Could not start the browser renderer.")
}
