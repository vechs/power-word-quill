// Only used by PWQ Server's same-origin editor. The LAN share and standalone
// files never read credentials or issue requests to this API.
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
export function address(search) {
    const query = new URLSearchParams(search)
    const ids = ["workspace", "campaign", "session"].map(key => query.get(key))
    if (!ids.every(id => uuid.test(id))) throw Error("Invalid session link")
    return `/api/v1/workspaces/${ids[0]}/sessions/${ids[1]}/${ids[2]}`
}

const event = row => row.foundry || row.source === "Foundry"

export function feed(lines) {
    return lines.map((line, index) => {
        const {speaker, actor, text, tag, recording_offset_ms, source, duration_ms} = line
        // Never use a formatted wall-clock timestamp for a playback offset.
        const start_ms = line.start_ms ?? line.time.split(":").reduce((t, n) => 60*t + Number(n), 0)*1000
        const record = {seq:index+1, start_ms, source, recording_offset_ms:recording_offset_ms ?? null}
        if (Number.isSafeInteger(duration_ms)) record.end_ms = start_ms + duration_ms
        if (event(line)) {
            record.type = "foundry"
            record.foundry = {user:speaker, token:actor, text}
        } else Object.assign(record, {type:"speech", speaker, actor, text, tag})
        return JSON.stringify(record) + "\n"
    }).join("")
}

export function corrections(lines) {
    const pending = new Map()
    let operation
    return {
        edit(index, speaker, actor, text, tag) {
            const row = lines[index]
            if (!row || event(row)) throw Error("Read-only event")
            const values = {speaker:speaker.trim(), actor:actor.trim() || null, text:text.trim(), tag}
            for (const key of Object.keys(values)) if (values[key] === row[key]) delete values[key]
            if (Object.keys(values).length) pending.set(index, {id:row.id, ...values})
            else pending.delete(index)
            operation = undefined
            return pending.size > 0
        },
        request(base) {
            // Reuse the operation ID if the server committed but its response was lost.
            operation ??= crypto.randomUUID()
            return {base, operation_id:operation, changes:Array.from(pending.values())}
        },
        commit() {
            for (const [index, change] of pending) Object.assign(lines[index], change)
            pending.clear()
            operation = undefined
        }
    }
}

// Resolve only explicit field edits against stable row IDs. Removed or converted
// events cannot be resurrected and both sides stay untouched until confirmation.
export function compare(lines, changes, latest) {
    const originals = new Map(lines.map(line => [line.id, line]))
    const current = new Map(latest.map((line, index) => [line.id, {line, index}]))
    const review = []
    for (const {id, ...patch} of changes) {
        const original = originals.get(id)
        const {line, index} = current.get(id) ?? {}
        const missing = !line || event(line)
        for (const [key, mine] of Object.entries(patch)) {
            if (!missing && line[key] === mine) continue
            const conflict = missing || line[key] !== original[key]
            review.push({key, mine, theirs:missing ? undefined : line[key], index,
                original:original[key], time:original.time, missing:Boolean(missing),
                keep:conflict ? undefined : true})
        }
    }
    return review
}

function connection(url, token) {
    const valid = () => sessionStorage.getItem("pwq.token") === token
    return async (suffix = "", post) => {
        if (!valid()) return new Response(null, {status:401})
        const headers = {Authorization:"Bearer " + token}
        const options = {cache:"no-store", redirect:"error", credentials:"omit", mode:"same-origin", headers}
        if (post) {
            headers["Content-Type"] = "application/json"
            options.method = "POST"
            options.body = JSON.stringify(post)
        }
        const response = await fetch(url + suffix, options)
        if (!valid()) return new Response(null, {status:401})
        return response
    }
}

async function snapshot(request) {
    const response = await request()
    if (!response.ok) throw Error("Session unavailable")
    const data = await response.json()
    if (!Number.isSafeInteger(data.version) || !data.lines.length ||
        new Set(data.lines.map(l=>l.id)).size !== data.lines.length) throw Error("Session unavailable")
    return data
}

function session(request, {name, lines, version}, review = []) {
    const edits = corrections(lines)
    const display = lines.slice()
    for (const {index, key, mine, keep, missing} of review) {
        if (keep == null || (missing && keep)) throw Error("Unresolved conflict")
        if (keep) display[index] = {...display[index], [key]:mine}
    }
    let dirty = false
    display.forEach((line, index) => {
        if (line !== lines[index]) dirty = edits.edit(index, line.speaker, line.actor ?? "", line.text, line.tag)
    })
    let base = version
    return {
        name, text:feed(display), edit:edits.edit, dirty,
        async review() {
            const latest = await snapshot(request)
            const fields = compare(lines, edits.request(base).changes, latest.lines)
            return {fields, resolve:() => session(request, latest, fields)}
        },
        async save() {
            const result = await request("/edit", edits.request(base))
            if (!result.ok) return result.status
            const saved = await result.json()
            if (!Number.isSafeInteger(saved.version)) throw Error("Unknown revision")
            base = saved.version
            edits.commit()
            return 200
        }
    }
}

export async function openRemote(search) {
    const url = address(search)
    const token = sessionStorage.getItem("pwq.token")
    if (!token) throw Error("Sign in required")
    const request = connection(url, token)
    return session(request, await snapshot(request))
}
