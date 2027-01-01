// This factory is bundled only on /demo. The normal browser never loads the
// fixture. The demo page's CSP also forbids network APIs and form submissions.
function lanternDemo() {
    const key='pwq.lantern-demo.v1'+(serverBase()==='/demo'?'':serverBase())
    const halfHour=30*60*1000
    const period=()=>Math.floor(Date.now()/halfHour)
    const members=[{user_id:'demo',name:'Demo'}]
    const authors=[...new Set(Object.values(lanternCoast.discussions).flatMap(d=>d.comments.map(c=>c.author)))]
    const speakers=new Set(lanternCoast.lines.map(l=>l.speaker))
    for(const name of speakers)members.push({user_id:authors.shift()||name,name})
    let state, slot, ticker
    function save(next){
        // Commit only after the browser accepted the complete change.
        try { sessionStorage.setItem(key, JSON.stringify({slot,data:next})) }
        catch { throw Error('Demo storage is full or disabled. Allow tab storage or reset the demo.') }
        state=next
    }
    function restore(){
        const stored=sessionStorage.getItem(key)
        if(!stored)return
        const previous=JSON.parse(stored)
        enter(previous)
    }
    function enter(previous){
        slot=period()
        save(previous?.slot===slot ? previous.data : structuredClone(lanternCoast))
        workspace={id:'sample',user_id:'demo',role:'owner'}
        avatarLabel(state.profile?.display_name||'demo')
        selected={campaign_id:'coast',id:'coast/'+state.id,campaign:state.campaign,name:state.name}
        catalog={sessions:[selected]}
        $('account').hidden=$('library').hidden=false
        $('gate').hidden=true
        tick()
        ticker=setInterval(tick,1000)
        return paint().catch(report)
    }
    function restart(logout=false){
        clearInterval(ticker)
        if(logout)sessionStorage.removeItem(key)
        else {
            slot=period()
            save(structuredClone(lanternCoast))
        }
        // Discard even unsaved forms, decoded images and in-flight previews.
        state=null
        $('popup').close()
        $('library').hidden=true
        location.reload()
    }
    function tick(){
        if(!state)return
        const remaining=Math.ceil(((slot+1)*halfHour-Date.now())/1000)
        if(remaining<=0||remaining>halfHour/1000){restart();return}
        $('clock').textContent=[Math.floor(remaining/60),remaining%60].map(n=>String(n).padStart(2,'0')).join(':')
    }
    function mount(){
        $('login').onsubmit=e=>{
            e.preventDefault()
            const fields=new FormData(e.target)
            e.target.reset()
            if(fields.get('username')!=='demo'||fields.get('password')!=='demo'){
                notice('Use demo for both the username and the password.')
                return
            }
            try { return enter() } catch(error){report(error)}
        }
        $('logout').onclick=()=>restart(true)
        $('restart').onclick=async()=>{if(await ask('Discard your demo changes and start again?'))restart()}
        window.addEventListener('pageshow',tick)
        document.addEventListener('visibilitychange',tick)
        try {
            // The in-app tour opens once. Consume the fragment before entering
            // so signing out or refreshing cannot silently sign the visitor back in.
            if(location.hash==='#pwq-demo'){
                // A periodic reset reloads this URL. Preserve the explicit
                // renderer choice while consuming the one-use tour fragment.
                const classic=new URLSearchParams(location.search).get('classic')==='1'
                history.replaceState(null,'',location.pathname+(classic?'?classic=1':''))
                enter()
            } else restore()
        } catch(error){report(error)}
    }

    function thread(data,id,route,body,after){
        const discussion=data.discussions[id]??={comments:[],reactions:[],total:0}
        const {comments}=discussion
        if(!route)return {...discussion,comments:comments.slice(after,after+50),more:comments.length>after+50}
        if(route==='preferences')discussion.following=body.following
        else if(route==='reactions'){
            const target=body.comment_id?comments.find(c=>c.id===body.comment_id):discussion
            const reactions=target.reactions??=[]
            const reaction=reactions.find(r=>r.emoji===body.emoji)
            if(!reaction)reactions.push({emoji:body.emoji,count:1,mine:true})
            else if(reaction.mine!==body.active){
                reaction.mine=body.active
                reaction.count+=body.active?1:-1
                if(!reaction.count)reactions.splice(reactions.indexOf(reaction),1)
            }
        }else if(route.startsWith('comments/')){
            comments.push({id:route.split('/')[1],author:'demo',seq:++discussion.total,text:body.text,
                created_at:new Date().toISOString(),reply_to_seq:comments.find(c=>c.id===body.reply_to)?.seq})
        }else throw Error('Unknown discussion action.')
    }

    function update(data,id,action,body,method,after){
        const existing=data.items.find(m=>m.id===id)
        if(method==='GET'){
            if(action==='image')return existing.png||existing.cover
            if(action.startsWith('images/'))return existing.images.find(i=>i.id===action.split('/')[1]).png
        }
        if(action==='discussion'||action.startsWith('discussion/')){
            return thread(data,id,action.slice('discussion/'.length),body,after)
        }
        if(method==='DELETE'){
            delete data.discussions[id]
            data.items=data.items.filter(m=>m.id!==id)
            for(const m of data.items)m.related=m.related.filter(other=>other!==id)
            return
        }
        if(method!=='PUT'||(existing?.version||0)!==body.base)throw Error('Please reopen this entry.')
        if(action==='unshare'){
            delete data.discussions[id]
            Object.assign(existing,{visibility:'private',recipients:[],version:existing.version+1})
        }else if(action.startsWith('secrets/')){
            existing.secrets.find(s=>s.id===action.split('/')[1]).revealed=body.revealed
            existing.version++
        }else if(!action||action==='illustrated'){
            if(audienceChanged(existing,body.visibility,body.recipients))delete data.discussions[id]
            const item={related:[],...existing,...body,id,author:'demo',version:body.base+1}
            if(item.kind!=='knowledge'&&!existing?.status)delete item.status
            if(body.png!==undefined)delete item.cover
            item.has_image=!!(item.png||item.cover)
            item.images=(body.images||[]).map(image=>({...image,
                png:image.png??existing?.images?.find(i=>i.id===image.id)?.png}))
            item.secrets=(body.secrets||[]).map(s=>({...s,revealed:!!existing?.secrets?.some(
                old=>old.id===s.id&&old.text===s.text&&old.revealed)}))
            item.time=data.lines.find(l=>l.id===item.line)?.time
            if(existing)data.items[data.items.indexOf(existing)]=item
            else data.items.unshift(item)
        }else throw Error('Unknown material action.')
    }

    // Match the operations used by the shared transcript and notebook views.
    // Unsupported requests must never fall through to the real server.
    function request(path,method,body){
        if(!state||slot!==period()){tick();throw Error('This demo has expired.')}
        const [route,query]=path.split('?')
        const data=structuredClone(state)
        if(route==='/account/settings'){
            if(method==='GET')return data.profile||{username:'demo',display_name:'',default_visibility:'private',version:0}
            data.profile={...body,username:'demo',version:body.base+1}
            save(data)
            return data.profile
        }
        if(method==='GET'&&route===root()+'/members')return members
        if(method==='GET'&&route===materialsPath())return data.items
        let result
        const emojiPath=root()+'/campaigns/'+selected.campaign_id+'/emojis'
        if(route===emojiPath && method==='GET')return data.emojis||[]
        if(route.startsWith(emojiPath+'/')){
            const name=route.slice(emojiPath.length+1)
            const list=data.emojis??=[]
            if(method==='PUT'){
                if(list.length>=32 || list.some(i=>i.name===name))throw Error('Name already in use or campaign emoji limit reached.')
                list.push({name,png:body.png})
            }else if(method==='DELETE'){
                data.emojis=list.filter(i=>i.name!==name)
                for(const thread of Object.values(data.discussions)){
                    for(const target of [thread,...thread.comments]){
                        target.reactions=(target.reactions||[]).filter(r=>r.emoji!==':'+name+':')
                    }
                }
            }
        }else if(route===sessionPath()+'/edit'&&method==='POST'){
            if(body.base!==data.version)throw Error('Reopen the transcript to edit it.')
            for(const change of body.changes){
                const line=data.lines.find(l=>l.id===change.id)
                if(!line||line.source==='Foundry')throw Error('Choose a line of dialogue.')
                Object.assign(line,change)
            }
            data.version++
        }else if(route.startsWith(materialsPath()+'/')){
            const [id,...parts]=route.slice(materialsPath().length+1).split('/')
            result=update(data,id,parts.join('/'),body,method,Number(new URLSearchParams(query).get('after')))
        }else throw Error('This action is unavailable in the demo.')
        if(method!=='GET')save(data)
        return result
    }

    function inspect(item){
        openEntry={path:materialsPath(),id:item.id}
        tab='Materials'
        return paint()
    }
    function card(item){
        const b=button('',()=>inspect(item),'entry')
        b.append(el('small',item.category||item.kind),el('strong',item.title),
            el('span',item.text.replace(/[*#>]/g,'')))
        return b
    }
    function board(page,items){
        const lanes=block(page,'lanes')
        for(const [title,keys] of [
            [tr('Open questions'),['unverified','statement']],
            [tr('Player theories'),['theory']],
            [tr('Confirmed'),['confirmed']],
            [tr('Contradictions'),['contradiction']]
        ]){
            const matches=items.filter(m=>keys.includes(m.status))
            if(!matches.length&&keys.includes('contradiction'))continue
            const col=block(lanes,'lane')
            col.append(el('h3',title+' · '+matches.length))
            for(const item of matches)col.append(card(item))
        }
    }
    function timeline(page,items){
        const list=block(page,'events')
        const sort=button(tr('Newest first'),()=>{newest=!newest;render()})
        list.before(sort)
        let newest=false
        function render(){
            sort.textContent=newest?tr('Oldest first'):tr('Newest first')
            list.replaceChildren()
            const dated=items.filter(i=>i.event_date).sort((a,b)=>a.event_date.localeCompare(b.event_date))
            if(newest)dated.reverse()
            for(const item of [...dated,...items.filter(i=>!i.event_date)]){
                const row=block(list,'event')
                row.append(el('time',item.event_date||tr('Undated')),card(item))
            }
        }
        render()
    }
    function graph(page,items){
        const controls=block(page,'actions')
        const picker=el('select')
        picker.setAttribute('aria-label','Centre graph on entry')
        for(const item of items)picker.add(new Option(item.title,item.id))
        const history=[]
        const back=button(tr('Back'),()=>focus(history.pop(),false))
        const canvas=block(page,'constellation')
        const open=button(tr('Open entry'),()=>inspect(center),'primary')
        let center
        function focus(id,remember=true){
            if(remember&&center&&id!==center.id)history.push(center.id)
            center=items.find(m=>m.id===id)||items[0]
            picker.value=center.id
            back.disabled=!history.length
            canvas.replaceChildren()
            const edges=items.filter(m=>m.id!==center.id && (center.related.includes(m.id)||m.related.includes(center.id)))
            const spokes=document.createElementNS('http://www.w3.org/2000/svg','svg')
            spokes.setAttribute('viewBox','0 0 100 100')
            spokes.setAttribute('preserveAspectRatio','none')
            spokes.setAttribute('aria-hidden','true')
            canvas.append(spokes)
            function node(item,x,y,label){
                const current=item===center
                const b=button('',()=>current?inspect(item):focus(item.id),current?'hub':'neighbour')
                b.style.left=x+'%'
                b.style.top=y+'%'
                b.append(el('small',label),el('strong',item.title))
                canvas.append(b)
            }
            node(center,50,50,center.category||center.kind)
            canvas.style.minHeight=Math.max(27,edges.length*4.5)+'rem'
            edges.forEach((other,i)=>{
                const angle=i*2*Math.PI/edges.length
                const x=50+36*Math.cos(angle), y=50+36*Math.sin(angle)
                const edge=document.createElementNS(spokes.namespaceURI,'line')
                for(const [attr,value] of Object.entries({x1:50,y1:50,x2:x,y2:y}))edge.setAttribute(attr,value)
                spokes.append(edge)
                const out=center.related.includes(other.id), incoming=other.related.includes(center.id)
                node(other,x,y,out&&incoming?'↔ '+tr('Related'):out?'→ '+tr('Related'):'← '+tr('Backlinks'))
            })
            if(!edges.length)canvas.append(el('p','No linked entries yet.'))
        }
        picker.onchange=()=>focus(picker.value)
        controls.append(back,picker,open)
        focus(openEntry?.id||items.find(i=>i.cover==='beacon')?.id)
    }
    async function paint(focusLine){
        const epoch=++generation
        const data={...state,campaign_id:selected.campaign_id}
        const page=el('div',null,tab==='Materials'?'notebook-screen':'tour')
        const tabs=block(page,'actions section-tabs')
        tabs.append(el('h2',data.campaign))
        for(const [key,label] of [['Transcript',tr('Transcript')],['Materials',tr('Notebook')],['Board',tr('Board')],['Graph',tr('Graph')],['Timeline',tr('Timeline')]]){
            const b=button(label,()=>{tab=key;return paint()},tab===key?'active':'')
            b.setAttribute('aria-pressed',String(tab===key))
            tabs.append(b)
        }
        const claims=data.items.filter(m=>m.kind==='knowledge'||m.status)
        if(tab==='Transcript'){
            page.append(el('h1',data.name))
            transcript(page,data,sessionPath(),focusLine)
        }else if(tab==='Materials')await materials(page,data)
        else if(tab==='Graph'&&data.items.length)graph(page,data.items)
        else if(tab==='Graph')page.append(el('p',tr('No matching materials.')))
        else if(tab==='Board')board(page,claims)
        else if(tab==='Timeline')timeline(page,data.items.filter(m=>m.event_date||m.kind==='knowledge'))
        if(epoch!==generation)return
        $('view').replaceChildren(page)
        notice('')
        if(focusLine)$('line-'+focusLine)?.scrollIntoView({block:'center'})
        else window.scrollTo(0,0)
    }
    function localNotes(change){
        const data=structuredClone(state)
        const notes=data.localNotes??=[]
        if(!change)return notes
        data.localNotes=notes.filter(n=>n.id!==change.id)
        if(change.item)data.localNotes.unshift(change.item)
        save(data)
    }
    return {mount,request,draw:paint,localNotes}
}
