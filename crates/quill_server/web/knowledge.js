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
    const sources=new Set([focus.line,...(focus.citations||[]).map(c=>c.line)].filter(Boolean))
    for(const entry of items){
        if(entry.id===focus.id)continue
        if(entry.related?.includes(focus.id))incoming.push(entry)
        if(links.has(entry.id))outgoing.push(entry)
        if(focus.session && focus.session===entry.session &&
            (sources.has(entry.line)||entry.citations?.some(c=>sources.has(c.line))))evidence.push(entry)
    }
    return {incoming,outgoing,evidence}
}
// Only merge edges after both endpoints have passed the current view's filters.
function graphNeighbours(items,focus){
    const edges=storyEdges(items,focus)
    const nodes=new Map()
    for(const [edge,entries] of Object.entries(edges)){
        for(const entry of entries){
            if(!nodes.has(entry.id))nodes.set(entry.id,{entry})
            nodes.get(entry.id)[edge]=true
        }
    }
    return [...nodes.values()]
}

// A bounded ring keeps labels apart at any zoom level. The same native buttons
// become a list on narrow screens, retaining their names and keyboard order.
function graphPositions(count){
    const corner=12,outer=15
    const slots=[[88,50],[85,outer],[50,outer],[corner,outer],
        [corner,50],[corner,85],[50,85],[85,85]]
    return Array.from({length:count},(_,i)=>slots[Math.round(i*slots.length/count)])
}
function graphLine(svg,x,y,{incoming,outgoing}){
    const group=document.createElementNS(svg.namespaceURI,'g')
    const path=document.createElementNS(svg.namespaceURI,'path')
    path.setAttribute('d','M 500 260 L '+x*10+' '+y*5.2)
    if(!incoming&&!outgoing)path.classList.add('evidence-link')
    group.append(path)
    if(incoming||outgoing){
        const arrow=document.createElementNS(svg.namespaceURI,'path')
        const angle=Math.atan2((y-50)*5.2,(x-50)*10)*180/Math.PI
        arrow.setAttribute('transform','translate('+(250+x*5)+' '+(130+y*2.6)+') rotate('+angle+')')
        arrow.setAttribute('d',(incoming?'M 0 -6 L -8 0 L 0 6 ':'')+(outgoing?'M 0 -6 L 8 0 L 0 6':''))
        arrow.classList.add('link-arrow')
        group.append(arrow)
    }
    svg.append(group)
    return group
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
        const byId=new Map(items.map(item=>[item.id,item]))
        let current=byId.get(openEntry?.path===state.scope?openEntry.id:null)||items[0]
        const history=[]
        const tools=block(panel,'actions graph-tools')
        const picker=el('select')
        picker.setAttribute('aria-label',tr('Choose another entry'))
        for(const item of items)picker.add(new Option(item.title,item.id))
        const open=()=>visit(current)
        const back=actionIcon('previous',tr('Back'),()=>focus(byId.get(history.pop()),false))
        const graph=block(panel,'knowledge-graph')
        const pager=block(panel,'actions graph-pages')
        const position=el('output')
        let neighbours=[],offset=0
        const previous=actionIcon('previous',tr('Previous page'),()=>render(offset-8))
        const next=actionIcon('next',tr('Next page'),()=>render(offset+8))
        pager.append(previous,position,next)
        const list=button(tr('List'),()=>{
            state.list=!state.list
            display()
        },'graph-layout')
        function display(){
            graph.classList.toggle('as-list',!!state.list)
            list.setAttribute('aria-pressed',String(!!state.list))
        }
        tools.append(back,picker,button(tr('Open entry'),open,'primary'),el('div',null,'spacer'),list)
        picker.onchange=()=>focus(byId.get(picker.value))
        function focus(item,remember=true){
            if(!item||item===current)return
            if(remember){
                history.push(current.id)
                if(history.length>32)history.shift()
            }
            current=item
            render(0)
            picker.focus({preventScroll:true})
        }
        function render(start){
            if(start<0||(start>0&&start>=neighbours.length))return
            if(start===0){
                openEntry={path:state.scope,id:current.id}
                picker.value=current.id
                back.disabled=!history.length
                neighbours=graphNeighbours(items,current)
            }
            offset=start
            const page=neighbours.slice(start,start+8)
            pager.hidden=neighbours.length<=8
            previous.disabled=start===0
            next.disabled=start+page.length>=neighbours.length
            position.textContent=(start+1)+'–'+(start+page.length)+' / '+neighbours.length
            const svg=document.createElementNS('http://www.w3.org/2000/svg','svg')
            svg.setAttribute('viewBox','0 0 1000 520')
            svg.setAttribute('preserveAspectRatio','none')
            svg.setAttribute('aria-hidden','true')
            graph.replaceChildren(svg)
            function node(item,x,y,label,run,hub){
                const b=button('',run,hub?'graph-node graph-hub':'graph-node')
                b.style.left=x+'%'
                b.style.top=y+'%'
                b.title=item.title+' · '+label
                const kind=item.category?tr(item.category):item.kind==='handout'?tr('Handout'):tr('Note')
                b.append(el('small',kind),el('strong',item.title),el('span',label))
                graph.append(b)
                return b
            }
            const hub=node(current,50,50,tr('Links')+' · '+neighbours.length,open,true)
            hub.setAttribute('aria-label',tr('Open entry')+' · '+current.title)
            if(!page.length)graph.append(el('p',tr('No further visible links.'),'graph-empty'))
            const points=graphPositions(page.length)
            for(const [index,edge] of page.entries()){
                const [x,y]=points[index]
                const line=graphLine(svg,x,y,edge)
                const labels=[]
                if(edge.incoming)labels.push(tr('Incoming links'))
                if(edge.outgoing)labels.push(tr('Outgoing links'))
                if(edge.evidence)labels.push(tr('Shared evidence'))
                const b=node(edge.entry,x,y,labels.join(' · '),()=>focus(edge.entry))
                b.onfocus=b.onpointerenter=()=>line.classList.add('active')
                b.onblur=b.onpointerleave=()=>line.classList.remove('active')
            }
        }
        display()
        render(0)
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
