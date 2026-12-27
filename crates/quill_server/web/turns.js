// The server scopes each atomic edit to a session revision. Keep only the
// previous labels in memory, never an entire transcript or an offline copy.
let lastTurn
function turnRows(lines,line,whole){
    const anchor=lines.indexOf(line)
    const match=row=>row&&!row.foundry&&row.source!=='Foundry'&&row.speaker===line.speaker&&
        (row.actor||null)===(line.actor||null)
    if(anchor<0||!match(line))return []
    let from=anchor,to=anchor+1
    if(whole)while(from&&match(lines[from-1]))from--
    while(match(lines[to]))to++
    return lines.slice(from,to)
}

function turnControls(page,data,path){
    const epoch=accountNumber
    const current=()=>epoch===accountNumber && selected && path===sessionPath() &&
        tab==='Transcript' && page.isConnected && page.contains(actions) && selected.access?.transcript!==false
    const canEdit=()=>current() && editor() && selected.access?.edit!==false
    const stale=()=>Error(tr('This entry changed. Review the current version.'))
    const matches=entry=>entry && entry.epoch===epoch && entry.path===path && entry.version===data.version
    const actions=page.querySelector('.section-tabs')||block(page,'actions')
    if(!matches(lastTurn)||!editor()||selected.access?.edit===false)lastTurn=null
    const history=lastTurn

    async function apply(changes,previous){
        if(!canEdit())throw stale()
        const result=await request(path+'/edit','POST',{base:data.version,operation_id:uid(),changes})
        if(epoch!==accountNumber||!selected||path!==sessionPath()||selected.access?.edit===false)return
        lastTurn=previous ? {epoch,path,version:result.version,changes:previous} : null
        await refresh()
        // A websocket hint can deliver this revision before the HTTP response.
        if(epoch===accountNumber&&selected&&path===sessionPath()&&tab==='Transcript'&&
            String(selected.revision)===String(result.version)&&previous&&
            !$('view').querySelector('[data-undo-turn]'))await draw()
    }
    if(history){
        const undo=button(tr('Undo cascade'),async()=>{
            if(history!==lastTurn||!canEdit())throw stale()
            if(await ask(tr('Undo cascade')+' · '+history.changes.length+'?')){
                if(history!==lastTurn)throw stale()
                await apply(history.changes,null)
            }
        })
        undo.dataset.undoTurn='true'
        actions.append(undo)
    }
    if(selected.access?.copy!==false)actions.append(button(tr('Export'),()=>{
        const add=modal(tr('Export'),tr('Download'),async()=>{
            if(!current()||selected.access?.copy===false)throw stale()
            // No ?view=true. Revalidate the copy grant even after a revocation
            // whose notification has yet to reach this browser.
            const fresh=await request(path)
            if(!current()||selected.access?.copy===false||fresh.version!==data.version)throw stale()
            const [content,type]=sessionFile(fresh.lines,format.value)
            const url=URL.createObjectURL(new Blob([content],{type:type+';charset=utf-8'}))
            const a=link('',url)
            a.download='PWQ-'+fresh.id+'.'+format.value
            a.click()
            setTimeout(()=>URL.revokeObjectURL(url),30000)
        })
        const format=add(tr('Transcript'),'txt','select',[[tr('Plain text (.txt)'),'txt'],[tr('CSV (.csv)'),'csv'],[tr('SRT (.srt)'),'srt']])
        format.parentElement.after(el('small',tr('Speaker and actor names are included. Check the dialogue for secrets.')))
    }))
    return line=>button(tr('Cascade…'),()=>{
        if(!canEdit())throw stale()
        const add=modal(tr('Cascade…'),tr('Save changes'),async()=>{
            const {rows,key,value}=plan()
            if(!rows.length)return false
            const changes=rows.map(row=>({id:row.id,[key]:value}))
            const previous=rows.map(row=>({id:row.id,[key]:row[key]??null}))
            if(!await ask(tr('Change {} entries in this scope? A correction will be published for each.').replace('{}',rows.length)))return false
            await apply(changes,previous)
        })
        const field=add(tr('Type'),'speaker','select',[[tr('Speaker'),'speaker'],[tr('Actor'),'actor'],[tr('Classification'),'tag']])
        const label=add(tr('Speaker'),line.speaker)
        const tag=add(tr('Classification'),line.tag,'select',['ic','ooc','narration','rules','table','unclassified'])
        const whole=add(tr('Whole turn'),'')
        whole.type='checkbox'
        const preview=el('output')
        whole.parentElement.after(preview,el('small',tr('Includes matching entries hidden by search.')))
        function plan(){
            const key=field.value
            const value=key==='tag'?tag.value:label.value.trim()||null
            const rows=key==='speaker'&&!value?[]:turnRows(data.lines,line,key==='speaker'&&whole.checked)
                .filter(row=>(row[key]||null)!==value)
            return {key,rows,value}
        }
        function update(){
            const {rows}=plan()
            preview.textContent=rows.length+' · '+(rows.length?rows[0].time+' → '+rows.at(-1).time:'—')
            $('draft').querySelector('button.primary').disabled=!rows.length
        }
        field.onchange=()=>{
            const key=field.value
            whole.parentElement.hidden=key!=='speaker'
            tag.parentElement.hidden=key!=='tag'
            label.parentElement.hidden=key==='tag'
            label.parentElement.firstChild.textContent=key==='speaker'?tr('Speaker'):tr('Actor')
            label.value=line[key]||''
            tag.value=line.tag
            update()
        }
        field.onchange()
        whole.onchange=label.oninput=tag.onchange=update
    })
}

function sessionFile(lines,format){
    const who=line=>[line.speaker,line.actor].filter(Boolean).join(' · ')
    if(format==='csv'){
        const cell=value=>{
            let text=String(value??'')
            if(/^[\s\uFEFF]*[=+@-]|^[\t\r\n]/.test(text))text="'"+text
            return '"'+text.replaceAll('"','""')+'"'
        }
        const keys=['time','recording_offset_ms','duration_ms','speaker','actor','tag','source','text']
        return [[keys.join(','),...lines.map(line=>keys.map(key=>cell(line[key])).join(','))].join('\r\n')+'\r\n','text/csv']
    }
    if(format==='srt'){
        const time=ms=>[Math.floor(ms/3600000),Math.floor(ms/60000)%60,Math.floor(ms/1000)%60]
            .map(n=>String(n).padStart(2,'0')).join(':')+','+String(ms%1000).padStart(3,'0')
        const valid=n=>Number.isSafeInteger(n)&&n>=0
        const timed=lines.filter(l=>valid(l.recording_offset_ms)&&l.text.trim()).sort((a,b)=>a.recording_offset_ms-b.recording_offset_ms)
        if(!timed.length)throw Error(tr('This entry needs its original source recording.'))
        return [timed.map((l,i)=>{
            const start=l.recording_offset_ms
            const duration=valid(l.duration_ms)&&l.duration_ms?l.duration_ms:2000
            const text=(who(l)+': '+l.text).replace(/[\r\n]+/g,' ').replaceAll('<','&lt;').replaceAll('>','&gt;')
            return [i+1,time(start)+' --> '+time(start+duration),text,''].join('\n')
        }).join('\n'),'application/x-subrip']
    }
    return [lines.map(l=>'['+l.time+'] '+who(l)+': '+l.text).join('\n')+'\n','text/plain']
}
