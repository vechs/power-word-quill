// PWQ Server only. Match by the compacted recording clock, never a display
// timestamp. A mixed recording cannot identify which speaker supplied a word.
const channel = source => {
    if (source === "Microphone" || source === "microphone") return "microphone"
    if (source === "Discord" || source === "speaker") return "speaker"
}

function spans(items, project) {
    const sorted = items.map(project).filter(Boolean).sort((a,b)=>a.start-b.start)
    let end = 0
    for (let i=0; i<sorted.length; i++) {
        const span = sorted[i]
        span.previous = end
        span.next = sorted[i+1]?.start ?? Infinity
        span.clear = span.start >= span.previous && span.end <= span.next
        end = Math.max(end, span.end)
    }
    return sorted
}

export function proposals(lines, track, segments, includeUnchanged=false) {
    const rows = spans(lines,(line,index)=>{
        const start = line.recording_offset_ms
        if (line.foundry || channel(line.source) !== track || !Number.isSafeInteger(start) || start<0) return
        const timed = Number.isSafeInteger(line.duration_ms) && line.duration_ms>0
        return {index,line,start,end:start+(timed ? line.duration_ms : 1),timed}
    })
    const turns = spans(segments,segment=>({
        segment, start:segment.start_ms, end:segment.end_ms
    }))
    let cursor = 0, skipped = 0
    const changes = []
    for (const turn of turns) {
        const {segment,start,end} = turn
        while (cursor<rows.length && rows[cursor].end<=start) cursor++
        const row = rows[cursor]
        // Require exactly one complete, isolated utterance on each side.
        // Exclude split or merged segments and large changes to the interval.
        if (!turn.clear || !row?.clear || !row.timed || start>=end ||
            turn.previous>row.start || turn.next<row.end || row.previous>start || row.next<end ||
            Math.abs(start-row.start)>500 || Math.abs(end-row.end)>500 ||
            2*(Math.min(end,row.end)-Math.max(start,row.start))<=Math.max(end-start,row.end-row.start)) {
            skipped++
            continue
        }
        const original = row.line.text
        const text = segment.text.trim()
        if (!includeUnchanged && text.replace(/\s+/gu," ")===original.trim().replace(/\s+/gu," ")) continue
        changes.push({index:row.index,start,end,original,text,speaker:row.line.speaker,words:segment.words})
    }
    return {changes,skipped}
}

export function comparable(primary, other) {
    return primary.id!==other.id && primary.version===other.version &&
        primary.track===other.track && primary.upload_id===other.upload_id &&
        Math.max(primary.start_ms??0,other.start_ms??0)<Math.min(primary.end_ms??Infinity,other.end_ms??Infinity)
}

// Compare each run to the same original utterance, then to one another.
// Keep entries where another model agrees with the original transcript.
export function compareSpeech(changes, lines, track, segments) {
    const other=proposals(lines,track,segments,true)
    const aligned=new Map(other.changes.map(item=>[item.index,item]))
    const matches=new Map(), differences=[]
    for(const [i,change] of changes.entries()) {
        const item=aligned.get(change.index)
        if (!item) continue
        const overlap=Math.min(item.end,change.end)-Math.max(item.start,change.start)
        if (2*overlap<=Math.max(item.end-item.start,change.end-change.start)) continue
        matches.set(i,item.text)
        if ((change.suggested??change.text).replace(/\s+/gu," ")!==item.text.replace(/\s+/gu," ")) differences.push(i)
    }
    return {matches,differences}
}

const uncertain = word=>Number.isFinite(word.confidence) && word.confidence<0.65

export function reviewSpeech(remote, tr, stage, pause, requested, ask, playbackBar) {
    const el = (tag,text)=>{
        const node = document.createElement(tag)
        if (text!=null) node.textContent = text
        return node
    }
    const button = (text,action)=>{
        const node = el("button",tr(text))
        node.type = "button"
        node.onclick = action
        return node
    }
    const dialog = el("dialog")
    dialog.id = "speech"
    const title = tr("Review speech")
    dialog.setAttribute("aria-label",title)
    const job = el("select")
    job.setAttribute("aria-label",title)
    job.hidden = true
    const other = el("select")
    other.setAttribute("aria-label",tr("Compare another speech result"))
    other.hidden = true
    const reading = el("aside")
    reading.setAttribute("role","status")
    let compared, comparing
    const difference = button("Next difference",()=>{
        const list=compared.differences
        navigate(list.find(i=>i>index) ?? list[0])
    })
    difference.hidden=true
    function showReading() {
        reading.replaceChildren()
        reading.hidden=!compared
        difference.hidden=!compared?.differences.length
        if (!compared) return
        difference.disabled=compared.differences.length===1 && compared.differences[0]===index
        difference.textContent=tr("Next difference")+" ("+compared.differences.length+")"
        reading.append(el("strong",tr("Other run")),el("p",compared.matches.get(index)??tr("No matching passage.")))
    }
    function clearComparison() {
        comparing?.abort()
        comparing=compared=undefined
        other.selectedIndex=0
        showReading()
    }
    other.onchange=async()=>{
        const candidate=jobs[Number(other.value)]
        const enabled=other.selectedIndex>0
        comparing?.abort()
        compared=undefined
        showReading()
        if (!enabled) return
        const controller=comparing=new AbortController()
        reading.hidden=false
        reading.textContent=tr("Comparing timed results…")
        try {
            const values=await result.compare(candidate,controller.signal)
            if (!controller.signal.aborted && dialog.open) {
                compared=values
                showReading()
            }
        } catch {
            if (!controller.signal.aborted && dialog.open) {
                other.selectedIndex=0
                reading.textContent=tr("Comparison unavailable. Refresh the session to check access.")
            }
        }
    }
    const message = el("p",tr("Loading…"))
    message.setAttribute("role","status")
    const audio = el("audio")
    audio.hidden = true
    const row = el("article")
    const actions = el("div")
    const progress = el("output")
    const back = button("Previous",()=>{ index--; render() })
    const next = button("Next",()=>{ index++; render() })
    const navigation = el("nav")
    navigation.setAttribute("aria-label",title)
    const jump = el("form")
    const number = el("input")
    number.type="number"
    number.min="1"
    number.required=true
    number.setAttribute("aria-label",tr("Suggestion number"))
    const go = el("button",tr("Go"))
    go.type="submit"
    jump.append(number,go)
    jump.onsubmit = event=>{
        event.preventDefault()
        if (number.checkValidity()) navigate(number.valueAsNumber-1)
    }
    let uncertainIndices = []
    const low = button("Next uncertain",()=>{
        navigate(uncertainIndices.find(i=>i>index) ?? uncertainIndices[0])
    })
    const fix = button("Fix checked suggestion",()=>{
        navigate(invalid.values().next().value)
        row.querySelector("textarea").focus()
    })
    function navigate(target) {
        if (!result?.changes[target]) return
        index=target
        render()
    }
    const pauseButton = button("Pause review",()=>dialog.close("pause"))
    const apply = button("Update draft",async()=>{
        if ([...edited].some(c=>!c.keep) &&
            !await ask(tr("Discard edits to unchecked suggestions?"))) return
        try {
            stage(result.stage())
            dialog.close()
        } catch { failure() }
    })
    apply.className = "primary"
    let result, jobs, loading, index=0, generation=0, seek=0
    const retry = button("Retry",()=>jobs ? job.onchange() : loadJobs())
    retry.hidden=true
    function beginRead() {
        loading?.abort()
        loading=new AbortController()
        retry.hidden=true
        message.textContent=tr("Loading…")
        return loading.signal
    }
    // Recalculate only the changed suggestion on input, even with thousands
    // of segments. The final staging pass still checks every chosen value.
    const chosen = new Set(), edited = new Set(), invalid = new Set()
    const pending = ()=>edited.size>0 || chosen.size>0
    const discard = ()=>!pending() || ask(tr("Discard unsaved changes?"))
    const close = async()=>{ if (await discard()) dialog.close() }
    const cancel = button("Cancel",close)
    dialog.oncancel = event=>{ event.preventDefault(); void close() }
    const unload = event=>{
        if (pending()) {
            event.preventDefault()
            event.returnValue = true
        }
    }
    function open() {
        dialog.returnValue=""
        document.body.append(dialog)
        dialog.showModal()
        window.addEventListener("beforeunload",unload)
    }
    function stop() {
        seek++
        audio.pause()
        audio.removeAttribute("src")
        audio.load()
        audio.hidden = true
    }
    dialog.onclose = ()=>{
        generation++
        loading?.abort()
        if (!compared) clearComparison()
        stop()
        window.removeEventListener("beforeunload",unload)
        dialog.remove()
        // Only the active reader retains this closure. Pausing drops the media
        // element's source, but keeps text edits and selection in tab memory.
        if (dialog.returnValue==="pause") pause(open)
    }
    navigation.append(back,progress,next,jump,low,difference)
    actions.append(pauseButton,fix,apply,cancel)
    dialog.append(el("h2",title),job,other,message,retry,navigation,row,playbackBar(audio,tr),actions)
    open()
    const failure = ()=>{ message.textContent=tr("Review failed. Check access and compare the latest version.") }
    const update = change=>{
        if (change) {
            if (change.keep) chosen.add(change)
            else chosen.delete(change)
            if (change.keep && (!change.text.trim() || change.text.trim()===change.original)) invalid.add(index)
            else invalid.delete(index)
        }
        fix.hidden=!invalid.size
        apply.textContent=tr("Update draft")+" ("+chosen.size+")"
        apply.disabled=!chosen.size || invalid.size>0
    }
    function render(){
        stop()
        row.replaceChildren()
        const change = result?.changes[index]
        progress.value = change ? (index+1)+" / "+result.changes.length : ""
        navigation.hidden=!change
        jump.hidden=result?.changes.length<2
        number.max=String(result?.changes.length ?? 0)
        number.value=String(index+1)
        low.hidden=!uncertainIndices.length || result?.changes.length<2
        low.disabled=uncertainIndices.length===1 && uncertainIndices[0]===index
        pauseButton.disabled=!change
        back.disabled=index===0
        next.disabled=!change || index+1===result.changes.length
        update()
        if (!change) return
        const stamp = [Math.floor(change.start/3600000),Math.floor(change.start/60000)%60,Math.floor(change.start/1000)%60]
            .map(n=>String(n).padStart(2,"0")).join(":")
        const play = button("Play recording",async()=>{
            const ticket = ++seek
            try {
                const source = await remote.listen(change.index,jobs[selected].track)
                if (ticket!==seek || !dialog.open) return
                if (source!==audio.getAttribute("src")) audio.src=source
                audio.hidden=false
                audio.currentTime=change.start/1000
                await audio.play()
            } catch {
                if (ticket===seek) message.textContent=tr("No audio recording is available for this entry.")
            }
        })
        play.textContent+=" · "+stamp
        const original = el("p",change.original)
        const proposal = el("label",tr("Suggestion"))
        const text = el("textarea")
        text.value=change.text
        text.rows=4
        change.suggested ??= change.text
        text.oninput=()=>{
            change.text=text.value
            if (change.text===change.suggested) edited.delete(change)
            else edited.add(change)
            update(change)
        }
        proposal.append(text)
        const choose = el("label")
        const tick = el("input")
        tick.type="checkbox"
        tick.checked=!!change.keep
        tick.onchange=()=>{change.keep=tick.checked; update(change)}
        choose.append(tick," "+tr("Use this change"))
        row.append(play,el("strong",change.speaker+" · "+tr("Original")),original,reading,proposal)
        if (compared) showReading()
        const flagged = change.words.filter(uncertain)
        if(flagged.length) row.append(el("small",tr("Low transcription confidence")+" · "+
            flagged.map(w=>w.text+" ("+Math.round(w.confidence*100)+"%)").join(", ")))
        row.append(choose)
    }
    let selected = 0
    job.onchange = async()=>{
        if (!await discard()) { job.selectedIndex=selected; return }
        clearComparison()
        other.hidden=true
        other.replaceChildren(new Option(tr("Compare another result…"),""))
        selected=job.selectedIndex
        const ticket = ++generation
        chosen.clear()
        invalid.clear()
        edited.clear()
        index=0
        result=undefined
        uncertainIndices=[]
        render()
        const signal=beginRead()
        try {
            const comparison = await remote.proposals(jobs[selected],signal)
            if (ticket!==generation || !dialog.open) return
            result=comparison
            for (const [i,candidate] of jobs.entries()) {
                if (comparable(jobs[selected],candidate)) other.add(new Option(job.options[i].text,String(i)))
            }
            other.hidden=!result.changes.length || other.options.length<2
            result.changes.forEach((change,i)=>{
                if(change.words.some(uncertain)) uncertainIndices.push(i)
            })
            message.textContent=(comparison.changes.length ? tr("Only checked changes enter your draft.") :
                tr("Nothing to review in this section."))+
                (comparison.skipped ? " "+tr("Skipped {count} unclear timing matches.").replace("{count}",comparison.skipped) : "")
            render()
        } catch {
            if (ticket===generation && dialog.open) {
                failure()
                retry.hidden=false
            }
        }
    }
    async function loadJobs() {
        const signal=beginRead()
        let items
        try {
            items=await remote.speechJobs(signal)
        } catch {
            if (!signal.aborted && dialog.open) {
                failure()
                retry.hidden=false
            }
            return
        }
        if (signal.aborted || !dialog.open) return
        if (!items.length) {
            message.textContent=tr("No matching worker results. Check Jobs in the server library.")
            return
        }
        const target=requested ? items.findIndex(item=>item.id===requested) : 0
        if (target<0) {
            message.textContent=tr("This result is no longer available. Return to Jobs and check the session.")
            return
        }
        jobs=items
        for(const item of jobs) {
            const preset = item.model ? item.model[0].toUpperCase()+item.model.slice(1) : tr("Worker default")
            const when = item.started_ms ? new Date(item.started_ms).toLocaleString(document.documentElement.lang) : item.id.slice(0,8)
            const task = item.kind==="whisper" ? "Whisper" : "Rewhisper"
            const track = item.track==="microphone" ? tr("Microphone") : tr("Speaker audio")
            const span = item.start_ms==null ? "" : " · "+item.start_ms/1000+"–"+item.end_ms/1000+" s"
            job.add(new Option([task,preset,track,when].join(" · ")+span))
        }
        job.selectedIndex=target
        job.hidden=false
        void job.onchange()
    }
    render()
    void loadJobs()
}
