// Character choices are private. Accepting an invitation never publishes
// a player's other characters or silently assigns one from another campaign.
async function playerCharacters(campaign, name) {
    const space=workspace, epoch=accountNumber
    const path=campaign ? root()+'/campaigns/'+campaign+'/players' : null
    const valid=()=>epoch===accountNumber && workspace===space &&
        (!campaign || catalog?.sessions.some(row=>row.campaign_id===campaign))
    const [choices,roster]=await Promise.all([request('/account/players'),path?request(path):[]])
    if(!valid()||$('popup').open)return
    const title=campaign?name+' · '+tr('Characters'):tr('My characters')
    modal(title,tr('Done'),()=>{})
    const body=el('section')
    $('draft').prepend(body)
    body.dataset.players=campaign||'account'
    const current=()=>valid()&&body.isConnected&&$('popup').open
    async function change(url,method,payload,action) {
        if(!current() || (action&&!await ask(action)) || !current())return
        await request(url,method,payload)
        if(!current())return
        $('popup').close()
        await playerCharacters(campaign,name)
    }
    if(campaign){
        body.append(el('small',tr('Campaign members')))
        for(const row of roster){
            const item=block(body,'row card')
            item.append(el('strong',row.name),el('small','@'+row.username))
            if(row.can_set_level){
                const label=el('label',tr('Level'))
                const level=el('select')
                level.add(new Option(tr('Not set'),''))
                for(let n=1;n<=20;n++)level.add(new Option(String(n),String(n)))
                level.value=String(row.level??'')
                label.append(level)
                const save=button(tr('Save'),()=>change(path+'/'+row.id,'PUT',
                    {expected:row.level,level:level.value?Number(level.value):null}))
                save.disabled=true
                level.onchange=()=>{save.disabled=String(row.level??'')===level.value}
                item.append(label,save)
            }else if(row.level!=null)item.append(el('small',tr('Level')+' '+row.level))
            if(row.mine||ownsCampaign(campaign))item.append(button(tr('Remove from campaign'),()=>
                change(path+'/'+row.id,'DELETE',undefined,tr('Remove from campaign')+' · '+row.name+' · '+name+'?')))
        }
        if(campaignRole(campaign)==='viewer'&&!ownsCampaign(campaign))return
    }
    body.append(el('h3',tr('My characters')))
    const assigned=new Set(roster.map(item=>item.mine))
    for(const player of choices){
        if(assigned.has(player.id))continue
        const line=block(body,'row card')
        line.append(el('strong',player.name),el('small',player.id.slice(0,8)))
        if(path)line.append(button(tr('Add'),()=>
            change(path,'POST',{player_id:player.id},tr('Share this character with the campaign?')+' '+player.name+' · '+name)))
        else if(!player.assigned)line.append(actionIcon('delete',tr('Delete'),()=>
            change('/account/players/'+player.id,'DELETE',undefined,tr('Delete')+' · '+player.name+'?')))
    }
    const label=el('label',tr('New private character'))
    const input=el('input')
    input.maxLength=120
    label.append(input)
    const add=button(tr('Add'),async()=>{
        if(!input.value.trim())return input.focus()
        add.disabled=true
        try{await change('/account/players','POST',{name:input.value.trim()})}
        finally{add.disabled=false}
    })
    input.onkeydown=e=>{if(e.key==='Enter'&&!e.isComposing){e.preventDefault();add.click()}}
    block(body,'row').append(label,add)
}
