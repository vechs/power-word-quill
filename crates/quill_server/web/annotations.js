// The annotation revision guards the marker. The session version guards its line.
function orderedAnnotations(lines,entries){
    const positions=new Map(lines.map((line,i)=>[line.id,i]))
    return entries.filter(entry=>positions.has(entry.line))
        .sort((a,b)=>positions.get(a.line)-positions.get(b.line))
}
function sessionAnnotations(page,search,data,path){
    const version=data.version, account=accountNumber, view=generation
    const current=()=>account===accountNumber && view===generation && selected && path===sessionPath() && tab==='Transcript'
    const route=path+'/annotations'
    const kinds={chapter:tr('Chapter'),scene:tr('Scene'),flag:tr('Review later')}
    const stamp=new Map(data.lines.map(l=>[l.id,l.time]))
    const index=el('div',null,'session-markers')
    search.after(index)
    const sections={}
    for(const [key,title] of [['chapters',tr('Chapters')],['flags',tr('Review Queue')]]){
        const section=el('details')
        const header=el('summary')
        section.append(header)
        const body=block(section,'marker-list')
        index.append(section)
        sections[key]={header,body,title}
    }
    const byLine=new Map()
    let reviewers, sequence=0, showReviewed=false
    const validEdit=()=>current()&&editor()&&selected.access?.edit!==false
    async function save(input){
        if(!validEdit())throw Error(tr('This entry changed or was removed. Refresh the Review Queue.'))
        await request(route,'PUT',{...input,base:version})
        if(current())await reload()
    }
    function edit(line,entry){
        if(!validEdit())return
        const add=modal(entry?tr('Edit marker'):tr('New marker'),tr('Save'),async()=>{
            if(!validEdit() || !title.isConnected)throw Error(tr('This entry changed or was removed. Refresh the Review Queue.'))
            const flag=kind.value==='flag'
            await save({line,kind:kind.value,title:title.value.trim(),revision:entry?.revision??null,
                assignee:flag?member.value||null:null,resolved:flag&&status.value==='reviewed'})
        })
        const options=Object.entries(kinds).filter(([key])=>entry?entry.kind===key:
            !byLine.get(line)?.some(item=>item.kind===key)).map(([key,label])=>[label,key])
        const kind=add(tr('Type'),options[0][1],'select',options)
        kind.disabled=!!entry
        const title=add(tr('Title'),entry?.title||'')
        title.maxLength=160
        title.required=true
        const member=add(tr('Other reviewers'),entry?.assignee||'','select',[[tr('None'),''],
            ...Object.entries(reviewers).map(([id,name])=>[name,id]).sort(([a],[b])=>a.localeCompare(b))])
        const status=add(tr('Status'),entry?.resolved?'reviewed':'open','select',
            [[tr('Unreviewed'),'open'],[tr('Reviewed'),'reviewed']])
        kind.onchange=()=>{member.parentElement.hidden=status.parentElement.hidden=kind.value!=='flag'}
        kind.onchange()
        title.focus()
    }
    function render(items){
        const flags=items.filter(item=>item.kind==='flag')
        const pending=flags.filter(item=>!item.resolved)
        const chapters=items.filter(item=>item.kind!=='flag')
        const queue=showReviewed?flags:pending
        for(const [key,rows,count] of [['chapters',chapters,chapters.length],['flags',queue,pending.length]]){
            const {body,header,title}=sections[key]
            header.textContent=title+' · '+count
            body.replaceChildren()
            if(key==='flags')body.append(button(showReviewed?tr('Unreviewed'):tr('All issues'),()=>{
                showReviewed=!showReviewed
                render(items)
            }))
            if(!rows.length)body.append(el('small',tr('No quick markers yet.')))
            for(const item of rows){
                const row=block(body,'actions')
                const cue=button([stamp.get(item.line),item.resolved?tr('Reviewed'):kinds[item.kind],
                    item.title,item.reviewer].filter(Boolean).join(' · '),()=>current()&&draw(item.line),'cue')
                cue.title=tr('Jump to transcript entry')
                row.append(cue)
                if(reviewers)row.append(actionIcon('edit',tr('Edit'),()=>edit(item.line,item)),
                    actionIcon('delete',tr('Remove'),async()=>{
                        if(await ask(tr('Remove marker')+' · '+item.title+'?')){
                            await save({line:item.line,kind:item.kind,revision:item.revision,remove:true})
                        }
                    }))
            }
        }
        for(const head of page.querySelectorAll('[data-marker-line]'))paint(head)
    }
    function paint(slot){
        const line=slot.dataset.markerLine
        slot.replaceChildren()
        const entries=byLine.get(line)||[]
        for(const entry of entries){
            const label=(entry.resolved?tr('Reviewed'):kinds[entry.kind])+' · '+entry.title
            slot.append(reviewers?button(label,()=>edit(line,entry),'cue'):el('small',label))
        }
        if(reviewers&&entries.length<Object.keys(kinds).length){
            const add=button('＋',()=>edit(line))
            add.title=tr('New marker')+' · '+tr('Review later')
            add.setAttribute('aria-label',add.title+' · '+stamp.get(line))
            slot.append(add)
        }
    }
    async function reload(){
        const ticket=++sequence
        try{
            const response=await request(route+'?view=true')
            if(!current()||ticket!==sequence)return
            if(response.version!==version)return draw()
            reviewers=response.reviewers
            byLine.clear()
            const rows=orderedAnnotations(data.lines,response.annotations)
            for(const row of rows){
                if(!byLine.has(row.line))byLine.set(row.line,[])
                byLine.get(row.line).push(row)
            }
            render(rows)
        }catch(error){
            if(!current()||ticket!==sequence)return
            reviewers=null
            byLine.clear()
            render([])
            report(error)
        }
    }
    page.refreshAnnotations=reload
    void reload()
    return (head,line)=>{
        const slot=el('span',null,'marker-controls')
        slot.dataset.markerLine=line.id
        head.append(slot)
        paint(slot)
    }
}
