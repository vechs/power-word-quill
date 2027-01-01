import {checkBrowser} from './browser.mjs'

await checkBrowser('Campaign home',async()=>{
    const check=(ok,message)=>{if(!ok)throw Error(message)}
    const view=$('view')
    const click=async(title,parent=view)=>{
        const control=[...parent.querySelectorAll('button')].find(b=>b.querySelector('strong')?.textContent===title||b.textContent===title)
        check(control,'Missing '+title)
        await control.onclick()
    }
    const account=uid(), campaign=uid(), session=uid()
    workspace={id:uid(),user_id:account,role:'owner'}
    selected={id:campaign+'/'+session,campaign_id:campaign,campaign:'Crossing',name:'Launch',revision:'1'}
    catalog={sessions:[selected,{...selected,id:'notebook/'+campaign,notebook:true,name:'Empty notebook'},
        {...selected,id:'other/other',campaign_id:'other',campaign:'Elsewhere',name:'Another campaign'}]}
    const item={author:account,kind:'knowledge',category:'Session',text:'The voyage',title:'Opening',
        version:1,recipients:[],visibility:'campaign',changed_at:'2027-01-02T00:00:00Z'}
    const recap={...item,id:uid(),title:'Crossing',changed_at:'2027-01-03T00:00:00Z'}
    let items=[{...item,id:uid()},recap,{...item,id:uid(),category:'Quest',title:'Ferry',progress:'active'},
        {...item,id:uid(),category:'Quest',title:'Done quest',progress:'done'},
        {...item,id:uid(),kind:'note',title:'Maps'},{...item,id:uid(),kind:'handout',title:'Watch'},
        {...item,id:uid(),visibility:'gm',title:'Surprise',secrets:[{text:'do not include'}]}]
    const calls=[]
    request=async path=>{
        calls.push(path)
        if(path===materialsPath())return items
        if(path===root()+'/catalog?view=true')return catalog
        if(path===sessionPath()+'?view=true')return {id:session,campaign_id:campaign,lines:[],references:[]}
        throw Error('Unexpected request '+path)
    }
    tab='Home'
    await draw()
    check(calls.length===1&&calls[0]===materialsPath(),'Home requested more than visible materials')
    const text=view.textContent
    for(const name of ['Launch','Ferry','Watch','Maps','Surprise'])check(text.includes(name),'Missing '+name)
    for(const name of ['Done quest','Opening','Empty notebook','Another campaign','do not include'])
        check(!text.includes(name),'Home exposed '+name)
    check(view.querySelector('.home-recap strong').textContent===recap.title,'Latest recap')
    await click('Ferry')
    check(tab==='Knowledge'&&view.querySelector('article h1').textContent==='Ferry','Journal navigation')
    await click('Home')
    items=[recap]
    await refresh()
    check(!view.textContent.includes('Surprise'),'Revoked handout retained')
    let stale
    const active=request
    request=()=>new Promise(resolve=>stale=resolve)
    const pending=view.firstElementChild.refreshHome()
    request=active
    await view.firstElementChild.refreshHome()
    stale([{...recap,title:'Revoked'}])
    await pending
    check(!view.textContent.includes('Revoked'),'Stale projection')
    await click('Launch')
    check(tab==='Transcript','Session navigation')
    selected={...selected,notebook:true,access:{transcript:false,audio:false,copy:false}}
    catalog={sessions:[selected]}
    items=[]
    tab='Home'
    calls.length=0
    await draw()
    check(calls.length===1&&calls[0]===materialsPath()&&view.textContent.includes('Journal'),'Notebook only')
})
