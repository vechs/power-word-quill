// Real signed-in UI with synthetic API responses. No connection to a PWQ instance.
import {checkBrowser} from './browser.mjs'

async function probe(){
    const check=(ok,reason)=>{if(!ok)throw Error(reason+' '+$('problem').textContent+' '+$('notice').textContent)}
    const named=(label,scope=$('view'))=>{
        const target=[...scope.querySelectorAll('button')].find(b=>b.textContent===label)
        check(target,'Missing '+label)
        return target
    }
    const form=$('draft'),popup=$('popup')
    const submit=()=>form.onsubmit({preventDefault(){}})
    const manage=async()=>{
        $('manage').click()
        await named(tr('Security'),$('account-menu')).onclick()
    }
    const user={username:'robin',user_id:uid(),role:'owner'}
    const coast={...user,id:uid(),name:'Coast'}
    const islands={...user,id:uid(),name:'Islands',role:'player',campaign_id:workspaceOnly}
    const campaign={campaign_id:uid(),campaign:'Lighthouse',revision:0}
    const personal=[],spaces=[],players=[],roster=[],invitations=[]
    const other={campaign_id:uid(),campaign:'Guild',revision:0}
    let joined=false,extra=false
    connect=()=>{}
    answerDialogs(()=>true)
    request=async(url,method='GET',body)=>{
        if(url==='/account/settings')return user
        if(url==='/devices')return []
        if(url==='/oauth/providers')return {enabled:[],linked:[]}
        if(url==='/workspaces')return structuredClone(spaces)
        if(url==='/collections'){
            if(method==='POST'){
                check(!('workspace' in body)&&!('campaign' in body)&&body.base===0&&body.action==='write','Wrong personal scope')
                const item={...body,id:uid(),version:1,own:true,access:'private'}
                personal.push(item)
                return {id:item.id}
            }
            return {pages:structuredClone(personal),defaults:{access:'private',version:0}}
        }
        if(url==='/account/players'){
            if(method==='POST'){
                const player={id:uid(),name:body.name}
                players.push(player)
                return {id:player.id}
            }
            return structuredClone(players)
        }
        const owner='/workspaces/'+coast.id,player='/workspaces/'+islands.id
        if(url===owner+'/catalog?view=true')return {role:'owner',sessions:[],notebooks:extra?[campaign,other]:[campaign]}
        if(url===owner+'/invitations'&&method==='POST'){
            invitations.push(body)
            return {id:uid(),invitation:'sample'}
        }
        if(url===owner+'/usage')return {received:0,reserved:0,owner_limit:null,operator_limit:null}
        if(['/members','/role-hints','/workers'].some(route=>url===owner+route))return []
        if(url===player+'/catalog?view=true')return {role:'player',sessions:[],notebooks:joined?[campaign]:[]}
        if(url==='/join'&&method==='POST'&&body.invitation==='sample'){
            joined=true
            return {id:islands.id,campaign:campaign.campaign_id}
        }
        if(url===player+'/campaigns/'+campaign.campaign_id+'/players'){
            if(method==='POST'){
                check(body.player_id===players[0]?.id,'Wrong character assignment')
                roster.push({id:uid(),mine:body.player_id,name:players[0].name,username:user.username})
            }
            return structuredClone(roster)
        }
        if([owner,player].includes(url.split('/campaigns/')[0])&&url.endsWith('/'+campaign.campaign_id+'/materials'))return []
        throw Error('Unexpected route '+url)
    }
    await start()
    check($('workspace').hidden&&!workspace,'Account with no workspace')
    await named(tr('Libraries'),$('account')).onclick()
    await named(tr('New entry')).onclick()
    const title='Harbour <img>'
    form.querySelector('input').value=title
    form.querySelector('textarea').value='Snow on the quay'
    await submit()
    check(personal[0]?.title===title&&$('view').textContent.includes(title)&&!$('view').querySelector('img'),'Personal page')
    spaces.push(coast,islands)
    await start(coast.id)
    check($('workspace').value===coast.id&&selected?.campaign_id===campaign.campaign_id,'Active workspace')
    await manage()
    await named('Invite member').onclick()
    check(form.querySelectorAll('select')[1].value===workspaceOnly,'Workspace invite default')
    await submit()
    check(invitations[0]?.campaign_id===workspaceOnly&&!invitations[0].hold_sessions,'Workspace-only scope')
    popup.close()
    await named('Invite').onclick()
    await submit()
    check(invitations[1]?.campaign_id===campaign.campaign_id&&invitations[1].hold_sessions,'Campaign invite session gate')
    popup.close()
    extra=true
    await refresh()
    check($('view').querySelectorAll('.campaign-list .card').length===2,'Second campaign missing from Settings')
    extra=false
    await refresh()
    check(!$('view').textContent.includes(other.campaign),'Settings retained removed campaign')
    $('workspace').value=islands.id
    await $('workspace').onchange()
    check(workspace.id===islands.id&&!selected&&!$('sessions').textContent.includes(campaign.campaign),'Prior workspace campaign retained')
    await manage()
    await named(tr('My characters')).onclick()
    form.querySelector('input').value='Captain Lark'
    await named(tr('Add'),form).onclick()
    check(players.length===1&&!roster.length&&form.textContent.includes(players[0].name),'Private player creation')
    popup.close()
    await named('Join workspace').onclick()
    form.querySelector('input').value='sample'
    await submit()
    check(popup.open&&selected?.campaign_id===campaign.campaign_id&&form.querySelector('[data-players]')?.dataset.players===campaign.campaign_id,'Join did not offer character selection')
    await named(tr('Add'),form.querySelector('.card')).onclick()
    check(roster.length===1&&form.querySelectorAll('.card').length===1&&form.textContent.includes('@robin'),'Campaign character not refreshed')
    joined=false
    await refresh()
    check(!popup.open&&!selected&&!$('sessions').textContent.includes(campaign.campaign),'Campaign revocation retained roster')
}

await checkBrowser('Account hierarchy',probe)
