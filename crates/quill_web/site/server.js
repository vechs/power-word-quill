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
        if (!event(line) && score(line.confidence)) record.confidence = line.confidence
        if (event(line)) {
            record.type = "foundry"
            record.foundry = {user:speaker, token:actor, text}
        } else Object.assign(record, {type:"speech", speaker, actor, text, tag})
        return JSON.stringify(record) + "\n"
    }).join("")
}

export function corrections(lines) {
    const pending = new Map()
    // A missing reply can mean the server committed the patch. Reverting a
    // field locally must still express the user's intended value on retry.
    const unconfirmed = new Map()
    let operation
    return {
        edit(index, speaker, actor, text, tag) {
            const row = lines[index]
            if (!row || event(row)) throw Error("Read-only event")
            const values = {speaker:speaker.trim(), actor:actor.trim() || null, text:text.trim(), tag}
            for (const key of Object.keys(values)) {
                if (values[key] === (row[key] ?? null) && !unconfirmed.get(index)?.has(key)) delete values[key]
            }
            if (Object.keys(values).length) pending.set(index, {id:row.id, ...values})
            else pending.delete(index)
            operation = undefined
            return pending.size > 0
        },
        get dirty() { return pending.size > 0 },
        get unconfirmed() { return unconfirmed.size > 0 },
        lostReply() {
            for (const [index, patch] of pending) unconfirmed.set(index, new Set(Object.keys(patch)))
        },
        request(base) {
            // Reuse the operation ID if the server committed but its response was lost.
            operation ??= crypto.randomUUID()
            return {base, operation_id:operation, changes:Array.from(pending.values())}
        },
        commit() {
            for (const [index, change] of pending) {
                lines[index] = {...lines[index], ...change}
                if ("text" in change) {
                    delete lines[index].words
                    delete lines[index].confidence
                }
            }
            pending.clear()
            unconfirmed.clear()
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

function connection(url, token, key) {
    const valid = () => sessionStorage.getItem(key) === token
    const request = async (suffix = "", post, signal) => {
        if (!valid()) return new Response(null, {status:401})
        const headers = {Authorization:"Bearer " + token}
        const options = {cache:"no-store", redirect:"error", credentials:"omit", mode:"same-origin", headers}
        if (suffix.endsWith("/listen")) {
            options.method = "POST"
            options.credentials = "same-origin"
        } else if (post) {
            headers["Content-Type"] = "application/json"
            options.method = "POST"
            options.body = JSON.stringify(post)
        }
        // An offline server must not keep the draft locked indefinitely.
        const timeout = AbortSignal.timeout?.(post || suffix.endsWith("/listen") ? 30000 : 120000)
        options.signal = signal && timeout && AbortSignal.any ? AbortSignal.any([signal, timeout]) : timeout ?? signal
        const response = await fetch(url + suffix, options)
        if (!valid()) return new Response(null, {status:401})
        return response
    }
    request.url = url
    request.active = valid
    request.read = async response => {
        const value = await response.json()
        if (!valid()) throw Error("Account changed")
        return value
    }
    return request
}

const score = n => Number.isFinite(n) && n >= 0 && n <= 1
const aligned = (line, words) => Array.isArray(words) && words.length &&
    words.some(w => score(w?.confidence)) &&
    words.every(w => typeof w?.text === "string" && w.text.trim() &&
        (w.confidence == null || score(w.confidence))) &&
    words.map(w => w.text).join(" ") === line.text.trim().replace(/\s+/gu, " ")

function automatic(line, tracks) {
    const source = {Microphone:"microphone", microphone:"microphone", speaker:"speaker", Discord:"speaker"}[line.source]
    return tracks.find(t => t.track === source) ?? tracks.find(t => t.track === "mixed")
}

// Worker results are private, independent transcriptions. Borrow their scores
// only when one segment identifies one complete unchanged line on this track.
export function matchWords(lines, tracks, recording, segments, matches) {
    const buckets = new Map()
    lines.forEach((line, index) => {
        const offset = line.recording_offset_ms
        if (event(line) || !Number.isSafeInteger(offset) || offset < 0 ||
            automatic(line, tracks)?.upload_id !== recording.upload_id) return
        const bucket = Math.floor(offset/500)
        if (!buckets.has(bucket)) buckets.set(bucket, [])
        buckets.get(bucket).push(index)
    })
    const candidates = new Map()
    for (const segment of segments) {
        const near = Math.floor(segment.start_ms/500)
        const ids = [near-1,near,near+1].flatMap(key => buckets.get(key) ?? []).filter(index => {
            const line = lines[index], offset = line.recording_offset_ms
            return Math.abs(offset-segment.start_ms) <= 500 && segment.end_ms > offset &&
                (!line.duration_ms || segment.start_ms < offset+line.duration_ms) &&
                segment.text.trim() === line.text.trim()
        })
        if (ids.length !== 1) continue
        const index = ids[0]
        candidates.set(index, candidates.has(index) ? null : segment.words)
    }
    for (const [index, words] of candidates) {
        if (!matches.has(index) && aligned(lines[index], words)) matches.set(index, words)
    }
}

async function speechHistory(request, tracks, version, signal) {
    const response = await request("/jobs?speech=true",undefined,signal)
    if (!response.ok) throw Error("Jobs unavailable")
    // Older servers ignore the query. Check every identity here too and
    // never retain unrelated result text in an open or paused review.
    const jobs = await request.read(response)
    return jobs.filter(job=>uuid.test(job.id) && job.version===version && job.status==="completed" &&
        job.has_speech===true && ["whisper","rewhisper"].includes(job.kind) &&
        ["microphone","speaker","mixed"].includes(job.track) &&
        tracks.some(t=>t.track===job.track && t.upload_id===job.upload_id))
        .map(({id,kind,version,track,upload_id,model,start_ms,end_ms,started_ms})=>
            ({id,kind,version,track,upload_id,model,start_ms,end_ms,started_ms}))
}

async function timing(request, lines, version, tracks, original) {
    const matches = new Map()
    lines.forEach((line,index) => {
        if (!event(line) && aligned(line,line.words)) matches.set(index,line.words)
    })
    if (tracks.length && lines.some((l,i) => !event(l) && !matches.has(i))) {
        const jobs = await speechHistory(request,tracks,version).catch(()=>[])
        for (const recording of tracks.filter(t=>["microphone","speaker","mixed"].includes(t.track))) {
            const job = jobs.find(j => j.upload_id === recording.upload_id && j.track === recording.track)
            if (!job) continue
            const result = await request("/jobs/"+job.id)
            if (!result.ok) continue
            const detail = await request.read(result)
            if (detail.current_audio && detail.version === version && detail.id === job.id &&
                detail.upload_id === recording.upload_id && detail.track === recording.track) {
                matchWords(lines, tracks, recording, detail.segments, matches)
            }
        }
    }
    return Array.from(matches).filter(([i])=>lines[i].text===original[i].text)
        .sort(([a],[b])=>a-b).map(([i, words]) =>
        JSON.stringify({seq:i+1, words:words.map(({text,confidence,corrected})=>
            ({text,confidence:confidence??null,corrected:corrected===true}))})+"\n").join("")
}

async function snapshot(request) {
    const response = await request()
    if (!response.ok) throw Error("Session unavailable")
    const data = await request.read(response)
    const [campaign,session] = request.url.toLowerCase().split("/").slice(-2)
    if ((data.id != null && data.id.toLowerCase() !== session) ||
        (data.campaign_id != null && data.campaign_id.toLowerCase() !== campaign) ||
        !Number.isSafeInteger(data.version) || !data.lines.length ||
        new Set(data.lines.map(l=>l.id)).size !== data.lines.length) throw Error("Session unavailable")
    return data
}

function session(request, {name, lines, version}, review = [], speech) {
    const edits = corrections(lines)
    const display = lines.slice()
    for (const {index, key, mine, keep, missing} of review) {
        if (keep == null || (missing && keep)) throw Error("Unresolved conflict")
        if (keep) {
            display[index] = {...display[index], [key]:mine}
            if (key === "text") {
                delete display[index].confidence
                delete display[index].words
            }
        }
    }
    let saving = false
    display.forEach((line, index) => {
        if (line !== lines[index]) edits.edit(index, line.speaker, line.actor ?? "", line.text, line.tag)
    })
    let base = version
    let tracks
    const listTracks = async () => {
        const response = await request("/audio")
        if (!response.ok) throw Error("Recordings unavailable")
        return (await request.read(response)).filter(t=>uuid.test(t.upload_id) && /^[a-zA-Z0-9_-]{1,80}$/.test(t.track))
    }
    const recordings = async () => {
        if (!request.active()) throw Error("Account changed")
        // The toolbar and a linked review can start together. Share their
        // read, but never cache a rejected read across an explicit retry.
        tracks ??= listTracks().catch(error=>{ tracks=undefined; throw error })
        return tracks
    }
    async function readSegments(job,signal) {
        const {id,track,upload_id,version} = job
        if (edits.dirty || version!==base || !uuid.test(id) || !["speaker","microphone"].includes(track) ||
            !(await recordings()).some(t=>t.track===track && t.upload_id===upload_id)) throw Error("Stale review")
        const response = await request("/jobs/"+id,undefined,signal)
        if (!response.ok) throw Error("No speech result")
        const data = await request.read(response)
        if (edits.dirty || version!==base || !data.current_audio || data.id!==id || data.version!==base ||
            data.track!==track || data.upload_id!==upload_id) throw Error("Stale review")
        return data.segments
    }
    return {
        name, text:feed(display),
        get active() { return request.active() },
        get dirty() { return edits.dirty },
        get unconfirmed() { return edits.unconfirmed },
        edit(...values) {
            if (saving) throw Error("Save in progress")
            const changed = edits.edit(...values)
            if (!changed) speech = undefined
            return changed
        },
        recordings,
        async speechJobs(signal) {
            if (edits.dirty) throw Error("Unsaved changes")
            const jobs = await speechHistory(request,await recordings(),base,signal)
            return jobs.filter(job=>job.track !== "mixed")
        },
        async proposals(job,signal) {
            const {proposals,comparable,compareSpeech} = await import("./speech.js")
            const {id,track,upload_id,version} = job
            const segments=await readSegments(job,signal)
            const {changes,skipped} = proposals(lines,track,segments)
            const compare=async(other,signal)=>{
                if (!comparable(job,other)) throw Error("Incompatible jobs")
                return compareSpeech(changes,lines,track,await readSegments(other,signal))
            }
            return {changes,skipped,compare,stage(){
                if (!request.active() || edits.dirty || base!==version) throw Error("Session changed")
                const fields = changes.filter(c=>c.keep && c.text.trim()!==c.original)
                    .map(c=>({index:c.index,key:"text",mine:c.text.trim(),keep:true}))
                if (!fields.length || fields.some(f=>!f.mine)) throw Error("No changes")
                return session(request,{name,lines,version},fields,{job_id:id,track,upload_id})
            }}
        },
        async listen(index, selected) {
            const line = display[index]
            if (!Number.isSafeInteger(line?.recording_offset_ms) || line.recording_offset_ms < 0) throw Error("No offset")
            const list = await recordings()
            const source = selected ? list.find(t => t.track === selected) : automatic(line, list)
            if (!source) throw Error("No recording")
            const path = "/audio/"+source.track
            if (!(await request(path+"/listen")).ok) throw Error("Playback unavailable")
            return request.url+path+"?upload_id="+source.upload_id
        },
        async confidence() {
            const revision = base
            // The renderer folds sparse words into the initial rows. Never
            // attach current scores to a superseded copy of a corrected line.
            const data = await timing(request,lines,revision,await recordings().catch(()=>[]),display)
            if (revision !== base) throw Error("Session changed")
            return data
        },
        async newer() {
            const result = await request("?version_only=true")
            if (!result.ok) throw Error("Session unavailable")
            const stamp = await request.read(result)
            return Number.isSafeInteger(stamp.version) && stamp.version > base
        },
        async reload() {
            const latest = await snapshot(request)
            if (saving || latest.version < base) throw Error("Session changed")
            return session(request, latest)
        },
        async review() {
            if (speech) throw Error("Stale review")
            const latest = await snapshot(request)
            if (saving || latest.version < base) throw Error("Session changed")
            const fields = compare(lines, edits.request(base).changes, latest.lines)
            return {fields, resolve:() => session(request, latest, fields)}
        },
        async save() {
            if (saving || !edits.dirty) throw Error("No pending save")
            saving = true
            try {
                const result = await request(speech ? "/edit/speech" : "/edit", {...edits.request(base),...speech})
                if (!result.ok) {
                    if (result.status >= 500 || result.status === 408) edits.lostReply()
                    return speech && result.status===409 ? 412 : result.status
                }
                const saved = await request.read(result)
                if (!Number.isSafeInteger(saved.version) || saved.version !== base+1) throw Error("Unknown revision")
                base = saved.version
                speech = undefined
                edits.commit()
                return 200
            } catch (error) {
                edits.lostReply()
                throw error
            } finally {
                saving = false
            }
        }
    }
}

export async function openRemote(search, base = "") {
    const key = "pwq.token" + base
    const url = base + address(search)
    const token = sessionStorage.getItem(key)
    if (!token) throw Error("Sign in required")
    const request = connection(url, token, key)
    return session(request, await snapshot(request))
}
