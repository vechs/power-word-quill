// A paged, semantic presentation of the same filtered WebAssembly rows. No
// second feed, search implementation, recording lookup or correction history.
import {text_page} from "./quill_web.js"

export function createTextView(tr, names) {
    const el = (tag, text) => {
        const node = document.createElement(tag)
        if (text != null) node.textContent = text
        return node
    }
    const action = (label, click) => {
        const button = el("button", label)
        button.type = "button"
        button.onclick = click
        return button
    }
    const root = el("main")
    root.id = "transcript"
    root.setAttribute("aria-label",tr("Transcript"))
    root.hidden = true
    const nav = el("nav")
    nav.setAttribute("aria-label",tr("Transcript"))
    const count = el("output")
    count.setAttribute("aria-live","polite")
    count.tabIndex = -1
    const list = el("div")
    let start = 0
    const previous = action(tr("Previous page"),()=>show(start-1,true))
    const next = action(tr("Next page"),()=>show(start+list.childElementCount,true))
    nav.append(previous,count,next)
    root.append(nav,list)
    document.body.append(root)

    function article(row) {
        const {index,speaker,actor,tag,text,clock,playback,external} = row
        const item = el("article")
        item.tabIndex = -1
        item.id = "result-"+index
        const heading = el("h3",[speaker,actor].filter(Boolean).join(" · "))
        heading.id = "speaker-"+index
        item.setAttribute("aria-labelledby",heading.id)
        const label = el("span",row.event ? tr("Foundry event") : tr(names[tag]))
        const tools = el("div")
        tools.append(heading,label)
        const describe = name=>[name,speaker,actor,clock].filter(Boolean).join(" · ")
        if (Number.isSafeInteger(playback)) {
            const seek = action(clock,()=>window.pwq_play(playback,external,index))
            seek.setAttribute("aria-label",describe(tr("Play recording")))
            tools.append(seek)
        } else tools.append(el("span",clock))
        const edit = hint=>window.pwq_editor(index,speaker,actor,text,tag,hint)
        if (!row.event) {
            const button = action(tr("Edit"),()=>edit(""))
            button.setAttribute("aria-label",describe(tr("Edit")))
            tools.append(button)
        }
        const paragraph = el("p")
        let cursor = 0
        for (const word of row.words) {
            const token = text.slice(word.start,word.end)
            const button = action(token,()=>edit(JSON.stringify(word)))
            button.title = tr("Confidence")+" · "+Math.round(100*word.confidence)+"%"
            button.setAttribute("aria-label",token+" · "+button.title+" · "+tr("Edit"))
            paragraph.append(text.slice(cursor,word.start),button)
            cursor = word.end
        }
        paragraph.append(text.slice(cursor))
        item.append(tools,paragraph)
        return item
    }

    function show(position=start,focus=false,jump=false,edited) {
        if (root.hidden) return
        const page = JSON.parse(text_page(position))
        start = page.start
        const end = start + page.rows.length
        count.value = page.total ? (start+1)+"–"+end+" / "+page.total : tr("No matches")
        previous.disabled = !start
        next.disabled = end >= page.total
        const previousScroll = root.scrollTop
        list.replaceChildren(...page.rows.map(article))
        root.scrollTop = edited == null ? 0 : previousScroll
        if (edited != null) {
            // The editing dialog closes after this redraw. Its originating
            // button is no longer in the document, so restore focus by ID.
            requestAnimationFrame(()=>{
                if (root.hidden || document.activeElement !== document.body) return
                const target = document.getElementById("result-"+edited) ?? list.firstElementChild ?? count
                target.focus()
            })
        }
        const target = list.children[jump ? position-start : 0]
        if (target && jump) {
            target.setAttribute("aria-current","true")
            target.scrollIntoView({block:"nearest"})
        }
        if (target && focus) target.focus({preventScroll:true})
    }
    return {
        toggle(enabled,position) {
            root.hidden = !enabled
            for (const canvas of document.querySelectorAll("body > canvas")) {
                canvas.inert = enabled
                if (enabled) canvas.setAttribute("aria-hidden","true")
                else canvas.removeAttribute("aria-hidden")
            }
            if (enabled) show(Math.max(0,position),true,position>=0)
            else list.replaceChildren()
        },
        refresh(reset,edited) { show(reset ? 0 : start,false,false,edited) },
        jump(position) { show(Math.max(0,position),false,position>=0) }
    }
}
