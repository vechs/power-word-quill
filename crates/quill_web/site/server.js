// Only used by PWQ Server's same-origin editor. The LAN share and standalone
// files never read credentials or issue requests to this API.
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i
export function address(search) {
    const query = new URLSearchParams(search)
    const ids = ["workspace", "campaign", "session"].map(key => query.get(key))
    if (!ids.every(id => uuid.test(id))) throw Error("Invalid session link")
    return `/api/v1/workspaces/${ids[0]}/sessions/${ids[1]}/${ids[2]}`
}

export function feed(lines) {
    return lines.map((line, index) => {
        const {speaker, actor, text, tag, recording_offset_ms, source, duration_ms} = line
        // Never use a formatted wall-clock timestamp for a playback offset.
        const start_ms = line.start_ms ?? line.time.split(":").reduce((t, n) => 60*t + Number(n), 0)*1000
        const record = {seq:index+1, start_ms, source, recording_offset_ms:recording_offset_ms ?? null}
        if (Number.isSafeInteger(duration_ms)) record.end_ms = start_ms + duration_ms
        if (line.foundry) {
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
            if (!row || row.foundry) throw Error("Read-only event")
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

export async function openRemote(search) {
    const url = address(search)
    const token = sessionStorage.getItem("pwq.token")
    if (!token) throw Error("Sign in required")
    const options = {cache:"no-store", redirect:"error", credentials:"omit", mode:"same-origin",
        headers:{Authorization:"Bearer " + token}}
    const response = await fetch(url, options)
    if (!response.ok) throw Error("Session unavailable")
    const {name, lines, version} = await response.json()
    if (!Number.isSafeInteger(version) || !lines.length) throw Error("Session unavailable")
    const edits = corrections(lines)
    let base = version
    return {
        name, text:feed(lines), edit:edits.edit,
        async save() {
            if (sessionStorage.getItem("pwq.token") !== token) return 401
            const result = await fetch(url + "/edit", {...options, method:"POST",
                headers:{...options.headers, "Content-Type":"application/json"},
                body:JSON.stringify(edits.request(base))})
            if (!result.ok) return result.status
            const saved = await result.json()
            if (!Number.isSafeInteger(saved.version)) throw Error("Unknown revision")
            base = saved.version
            edits.commit()
            return 200
        }
    }
}
