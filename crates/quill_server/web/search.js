// Only the explicit save action persists terms. Avoid placing queries in
// browser history or URLs. Recheck both the campaign and each jump target.
function campaignSearch(page){
    const campaign=selected.campaign_id, path=root()+'/campaigns/'+campaign
    const ticket=generation, epoch=accountNumber, space=workspace
    const panel=el('details',null,'card')
    panel.append(el('summary',tr('Search campaign')))
    page.append(panel)
    const current=()=>generation===ticket && epoch===accountNumber && workspace===space &&
        selected?.campaign_id===campaign && panel.isConnected && panel.open
    const fields=block(panel,'actions'), input=el('input')
    input.maxLength=512
    input.autocomplete='off'
    input.placeholder=tr('Search campaign')
    input.setAttribute('aria-label',input.placeholder)
    const shortcuts=block(panel,'actions'), results=block(panel,'results')
    results.setAttribute('aria-live','polite')
    const choices=el('select')
    choices.setAttribute('aria-label',tr('Saved searches'))
    let job=0, requestNumber=0
    const sessions=()=>catalog.sessions.filter(s=>s.campaign_id===campaign&&!s.notebook&&s.access?.transcript!==false)
    const lookup=id=>sessions().find(s=>s.id===campaign+'/'+id)
    const signature=()=>JSON.stringify(sessions().map(s=>[s.id,s.revision,s.access?.revision]))
    let revision
    function clear(){
        job++
        results.replaceChildren()
    }
    page.refreshSearch=()=>{
        if(current() && signature()!==revision)clear()
    }
    async function run(after){
        if(!current())return
        const query=input.value.trim()
        clear()
        if(!query)return
        const turn=job
        revision=signature()
        const {rows,more}=await request(path+'/search','POST',{query,after})
        if(!current()||job!==turn||revision!==signature())return
        const index=new Map(sessions().map(s=>[s.id,s.name]))
        for(const row of rows){
            const name=index.get(campaign+'/'+row.session)
            if(name===undefined)continue
            const open=button(name+' · '+row.time+' · '+row.speaker,()=>{
                if(!current()||job!==turn)return
                const target=lookup(row.session)
                if(!target)return
                selected=target
                tab='Transcript'
                renderSessions()
                return draw(row.line)
            })
            const item=block(results,'row')
            item.append(open,el('span',row.text))
        }
        if(!results.childElementCount)results.append(el('p',tr('No matches')))
        const last=rows.at(-1)
        if(more && last)results.append(actionIcon('next',tr('Next'),()=>run([last.session,last.ordinal])))
    }
    async function reload(){
        if(!current())return
        const turn=++requestNumber
        const saved=await request(path+'/searches')
        if(!current()||turn!==requestNumber)return
        choices.replaceChildren(new Option(tr('Saved searches'),''))
        for(const item of saved)choices.add(new Option(item.query,item.id))
        shortcuts.hidden=!saved.length
    }
    choices.onchange=()=>{
        if(!choices.value)return
        input.value=choices.selectedOptions[0].text
        run().catch(report)
    }
    shortcuts.append(choices,actionIcon('delete',tr('Remove'),async()=>{
        const id=choices.value
        if(!current()||!id||!await ask(tr('Remove')+' “'+choices.selectedOptions[0].text+'”?'))return
        if(!current()||choices.value!==id)return
        await request(path+'/searches/'+id,'DELETE')
        await reload()
    }))
    fields.append(input,actionIcon('search',tr('Search'),()=>run(),'primary'),actionIcon('bookmark',tr('Save current search'),async()=>{
        const query=input.value.trim()
        if(!current()||!query)return
        await request(path+'/searches','POST',{query})
        await reload()
    }))
    fields.after(el('small','"…" · OR · -… · -speaker:"…" · actor:"…" · session:"…" · chapter:"…" · scene:"…" · source:microphone · is:flagged · tag:ic · has:highlight · colour:1'))
    input.oninput=()=>{choices.value='';clear()}
    input.onkeydown=e=>{
        if(e.key==='Enter'&&!e.isComposing){
            e.preventDefault()
            run().catch(report)
        }
    }
    panel.ontoggle=()=>{
        if(current()){
            input.focus()
            reload().catch(report)
        }else{
            requestNumber++
            choices.replaceChildren()
            clear()
        }
    }
}
