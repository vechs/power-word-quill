// Browser campaign views use only the current authorised material response.
// Keep the view choice, never cached document text or a second graph index.
let campaignView
function campaignViewState(){
    const scope=materialsPath()
    if(campaignView?.scope!==scope || campaignView.account!==accountNumber){
        campaignView={scope,account:accountNumber,mode:'journal',group:'status',reverse:false}
    }
    return campaignView
}
function openCampaignKnowledge(id){
    if(!workspace || !selected)return
    campaignViewState().mode='journal'
    unreadPath=null
    openEntry=id?{path:materialsPath(),id}:null
    tab='Knowledge'
    return draw()
}
function storyRange(item){
    return [item.event_date,item.event_end].filter(Boolean).join(' – ')
}
function questStages(){
    return {open:tr('To do'),active:tr('In progress'),blocked:tr('Blocked'),done:tr('Completed')}
}
function storyTimeline(items,reverse){
    return [...items].sort((a,b)=>{
        if(!a.event_date || !b.event_date)return Number(!a.event_date)-Number(!b.event_date)
        return a.event_date.localeCompare(b.event_date)*(reverse?-1:1)
    })
}
function storyEdges(items,focus){
    const incoming=[], outgoing=[], evidence=[]
    const links=new Set(focus.related)
    for(const entry of items){
        if(entry.id===focus.id)continue
        if(entry.related?.includes(focus.id))incoming.push(entry)
        if(links.has(entry.id))outgoing.push(entry)
        if(focus.session && focus.line && entry.session===focus.session && entry.line===focus.line)evidence.push(entry)
    }
    return {incoming,outgoing,evidence}
}
function knowledgePanels(reader,filter,inbox){
    const state=campaignViewState()
    const bar=el('div',null,'actions knowledge-nav')
    const panel=el('div',null,'knowledge-panel')
    reader.before(bar,panel)
    const buttons=new Map()
    function activate(mode){
        state.mode=mode
        filter.oninput()
    }
    for(const [key,label] of [['journal',tr('Journal')],['board',tr('Board')],['graph',tr('Graph')],['timeline',tr('Timeline')]]){
        const choice=button(label,()=>activate(key))
        buttons.set(key,choice)
        bar.append(choice)
    }
    if(typeof openCollection==='function')bar.append(button(tr('Transfer'),()=>openCollection('campaign')))
    const groups=el('select')
    groups.setAttribute('aria-label',tr('Board'))
    groups.add(new Option(tr('Group by status'),'status'))
    groups.add(new Option(tr('Group by collection'),'collection'))
    groups.add(new Option(tr('Quests')+' · '+tr('Progress'),'quests'))
    groups.value=state.group
    groups.onchange=()=>{state.group=groups.value;filter.oninput()}
    const order=actionIcon('descending',tr('Newest first'),()=>{
        state.reverse=!state.reverse
        filter.oninput()
    })
    filter.placeholder=tr('Search campaign')
    filter.setAttribute('aria-label',filter.placeholder)
    bar.append(groups,order,filter,inbox)

    function visit(item,mode='journal'){
        openEntry={path:state.scope,id:item.id}
        activate(mode)
    }
    function tile(item,mode){
        const card=button('',()=>visit(item,mode),'knowledge-tile')
        card.append(el('small',item.category||item.kind),el('strong',item.title),
            el('span',item.text.slice(0,110)))
        return card
    }
    function board(items){
        const lanes=block(panel,'knowledge-lanes')
        const stage=questStages()
        const entries=state.group==='quests'?items.filter(i=>i.category==='Quest'):items
        const columns=new Map()
        if(state.group==='quests')for(const title of Object.values(stage))columns.set(title,[])
        if(state.group==='status')for(const title of [tr('Open questions'),tr('Player theories'),tr('Confirmed'),tr('Contradictions')])columns.set(title,[])
        for(const entry of entries){
            const key=state.group==='quests'?stage[entry.progress||'open']:
                state.group==='collection'?entry.category||tr('Notebook'):
                entry.kind!=='knowledge'?tr('Notebook'):
                entry.status==='confirmed'?tr('Confirmed'):
                entry.status==='theory'?tr('Player theories'):
                entry.status==='contradiction'?tr('Contradictions'):tr('Open questions')
            if(!columns.has(key))columns.set(key,[])
            columns.get(key).push(entry)
        }
        for(const [title,rows] of columns){
            const column=block(lanes,'knowledge-lane')
            column.append(el('h3',title+' · '+rows.length))
            for(const entry of rows)column.append(tile(entry))
        }
    }
    function graph(items){
        const current=items.find(i=>openEntry?.path===state.scope && openEntry.id===i.id)||items[0]
        const picker=el('select')
        picker.setAttribute('aria-label',tr('Choose another entry'))
        for(const item of items)picker.add(new Option(item.title,item.id))
        picker.value=current.id
        picker.onchange=()=>visit(items[picker.selectedIndex],'graph')
        panel.append(picker)
        const {incoming,outgoing,evidence}=storyEdges(items,current)
        const links=block(panel,'knowledge-graph')
        function column(parent,label,neighbours){
            const section=block(parent,'knowledge-lane')
            section.append(el('h3',label+' · '+neighbours.length))
            if(!neighbours.length)section.append(el('p',tr('No further visible links.'),'muted'))
            for(const target of neighbours)section.append(tile(target,'graph'))
        }
        column(links,tr('Incoming links')+' →',incoming)
        const centre=block(links,'knowledge-centre')
        centre.append(tile(current),button(tr('Open entry'),()=>visit(current),'primary'))
        column(links,'→ '+tr('Outgoing links'),outgoing)
        if(evidence.length)column(panel,tr('Shared evidence'),evidence)
    }
    function timeline(items){
        for(const item of storyTimeline(items,state.reverse)){
            const row=block(panel,'knowledge-moment')
            row.append(el('span',storyRange(item)||tr('Undated')),tile(item))
        }
    }
    return items=>{
        for(const [key,choice] of buttons)choice.setAttribute('aria-pressed',String(state.mode===key))
        order.hidden=state.mode!=='timeline'
        if(!order.hidden)setActionIcon(order,state.reverse?'ascending':'descending',
            state.reverse?tr('Oldest first'):tr('Newest first'))
        groups.hidden=state.mode!=='board'
        reader.hidden=state.mode!=='journal'
        panel.replaceChildren()
        if(!reader.hidden)return false
        if(!items.length)panel.append(el('p',tr('No matching materials.')))
        else if(state.mode==='board')board(items)
        else if(state.mode==='graph')graph(items)
        else timeline(items)
        return true
    }
}
