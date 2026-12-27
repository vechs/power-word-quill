// Use only shared transcript rows and campaign materials the current account
// already has permission to read. Never contact a relay or resolve world UUIDs.
function eventKind(key){
    const labels={chat:tr('Chat'),roll:tr('Dice roll'),attack:tr('Attack'),damage:tr('Damage'),
        spell:tr('Spell'),check:tr('Check'),save:tr('Save (roll)'),initiative:tr('Initiative'),
        healing:tr('Healing'),action:tr('Action'),hero_point:tr('Hero Point reroll'),
        encounter_start:tr('Encounter start'),encounter_end:tr('Encounter end'),round:tr('Round'),turn:tr('Turn')}
    return Object.hasOwn(labels,key)?labels[key]:tr('Foundry event')
}
function eventResult(details){
    const total=details?.total
    if(!Number.isSafeInteger(total))return ''
    const valid=n=>Number.isInteger(n)&&n>=1&&n<=20
    const dice=details.dice?.faces
    let kept=[]
    if(Array.isArray(dice)&&dice.length>=2&&dice.length<=16&&dice.every(face=>
        valid(face?.value)&&valid(face.sides)&&face.value<=face.sides&&face.sides>=2&&
        ['kept','dropped','rerolled'].includes(face.state))){
        kept=dice.filter(face=>face.state==='kept').map(face=>face.value)
    }else if(valid(details.d20))kept=[details.d20]
    if(!kept.length)return String(total)
    const bonus=total-kept.reduce((sum,n)=>sum+n,0)
    const adjustment=bonus?(bonus>0?' + ':' − ')+Math.abs(bonus):''
    return kept.join(' + ')+adjustment+' = '+total
}
function sharedEvents(data,materials,canCopy){
    const links=new Map()
    if(canCopy)for(const item of materials){
        if(item.kind!=='knowledge'||item.session!==data.id||item.source_version!==data.version||!item.line)continue
        if(!links.has(item.line))links.set(item.line,[])
        links.get(item.line).push({id:item.id,title:item.title})
    }
    const events=[]
    for(const line of data.lines){
        if(line.foundry!==true&&line.source!=='Foundry')continue
        events.push({id:line.id,time:line.time,speaker:line.speaker,actor:line.actor,text:line.text,
            kind:eventKind(line.event_details?.kind),result:eventResult(line.event_details),
            links:links.get(line.id)||[]})
    }
    return events
}
async function foundryView(page,data){
    const account=accountNumber, path=sessionPath(), epoch=generation
    const active=()=>account===accountNumber&&epoch===generation&&selected&&sessionPath()===path&&tab==='Foundry'
    const canCopy=selected.access?.copy!==false
    const entries=canCopy?await request(materialsPath()):[]
    if(!active())return
    const events=sharedEvents(data,entries,canCopy)
    const tools=block(page,'actions')
    const filter=el('input')
    filter.type='search'
    filter.placeholder=tr('Search')
    filter.setAttribute('aria-label',tr('Recorded events'))
    const kind=el('select')
    kind.setAttribute('aria-label',tr('Type'))
    kind.add(new Option(tr('Events'),''))
    for(const label of new Set(events.map(e=>e.kind)))kind.add(new Option(label,label))
    const count=el('small')
    tools.append(kind,filter,count)
    const list=block(page,'shared-events')
    function show(limit=100){
        const term=filter.value.toLowerCase().trim()
        const rows=events.filter(e=>(!kind.value||kind.value===e.kind)&&
            [e.speaker,e.actor,e.kind,e.time,e.text,e.result,...e.links.map(link=>link.title)]
                .join(' ').toLowerCase().includes(term))
        count.textContent=tr('Recorded events')+' · '+rows.length
        list.replaceChildren()
        if(!rows.length)list.append(el('p',tr('No recorded events.'),'card'))
        for(const event of rows.slice(0,limit)){
            const card=block(list,'card')
            const header=block(card,'actions')
            header.append(el('strong','◆ '+event.kind),el('small',[event.time,event.speaker,event.actor].filter(Boolean).join(' · ')))
            if(event.result)header.append(el('strong',event.result,'event-result'))
            card.append(el('p',event.text))
            const actions=block(card,'actions')
            actions.append(button(tr('Open in transcript'),()=>{
                if(!active())return
                tab='Transcript'
                return draw(event.id)
            }))
            if(canCopy&&effectiveRole()!=='viewer'){
                actions.append(button(tr('New linked event'),()=>{
                    if(!active())return
                    return materialForm(data,undefined,event)
                }))
            }
            if(event.links.length){
                actions.append(el('small',tr('Knowledge')))
                for(const link of event.links)actions.append(button('↗ '+link.title,()=>active()&&openCampaignKnowledge(link.id)))
            }
        }
        if(rows.length>limit)list.append(button(tr('Show more'),()=>show(limit+100)))
    }
    filter.oninput=kind.onchange=()=>show()
    show()
}
