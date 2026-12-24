// The desktop projects rows into display order. Public feeds can include
// corrections and merges, so standalone files still use full replay.
export async function* batches(stream) {
    const reader = stream.pipeThrough(new TextDecoderStream("utf-8", {fatal: true})).getReader()
    let pending = "", limit = 32
    try {
        for (;;) {
            const {value, done} = await reader.read()
            if (done) break
            pending += value
            let start = 0, end = 0, lines = 0
            while ((end = pending.indexOf("\n", end)) !== -1) {
                end++
                if (++lines === limit) {
                    yield pending.slice(start, end)
                    start = end
                    lines = 0
                    limit = 512
                }
            }
            // Don't wait for the next packet before showing a partial page.
            const complete = pending.lastIndexOf("\n") + 1
            if (complete > start) {
                yield pending.slice(start, complete)
                limit = 512
            }
            pending = pending.slice(complete)
        }
        if (pending) throw Error("Incomplete transcript")
    } finally {
        await reader.cancel()
    }
}

export async function snapshot() {
    const [meta, feed] = await Promise.all([fetch("./session.json"), fetch("./session.jsonl")])
    if (!meta.ok || !feed.ok) throw Error()
    const {title, audio, count, references} = await meta.json()
    if (!Number.isSafeInteger(count) || count < 1 || !Array.isArray(audio) ||
        (audio.length && audio.length !== count)) throw Error()
    const rows = batches(feed.body)
    const {value: first} = await rows.next()
    if (!first) throw Error()
    return {title, audio, count, first, rows, references}
}

// Offer the first timestamps even while the WebAssembly renderer is starting.
// Only text nodes receive user data. The canvas takes over at the same position.
export function preview(container, first, audio, play) {
    for (const [index, line] of first.trimEnd().split("\n").entries()) {
        const row = JSON.parse(line)
        const item = document.createElement("article")
        const time = Math.floor(row.start_ms / 1000)
        const playable = Number.isInteger(audio[index])
        const stamp = document.createElement(playable ? "button" : "span")
        stamp.textContent = [Math.floor(time / 3600), Math.floor(time / 60) % 60, time % 60]
            .map(n => String(n).padStart(2, "0")).join(":")
        if (playable) stamp.onclick = () => play(row.recording_offset_ms, false, index)
        const heading = document.createElement("strong")
        const event = row.foundry
        heading.textContent = [event?.user ?? row.speaker, event?.token ?? row.actor].filter(Boolean).join(" · ")
        const body = document.createElement("div")
        if (index === 0) body.setAttribute("elementtiming", "pwq-first-line")
        body.textContent = event?.text ?? event?.kind ?? row.text
        item.append(stamp, heading, body)
        container.append(item)
    }
    container.hidden = false
}
