import {checkBrowser} from './browser.mjs'

await checkBrowser('Campaign',async()=>{
    const check=(ok,why)=>{if(!ok)throw Error(why)}
    $('gate').hidden=true
    $('library').hidden=false
    const view=$('view')
    const click=async(label,parent=view)=>{
        const button=[...parent.querySelectorAll('button')].find(element=>element.textContent===label)
        check(button,'No button '+label+' · '+$('notice').textContent)
        await button.onclick()
        check($('notice').hidden,$('notice').textContent)
    }
    const row=uid(), session=uid(), campaign=uid()
    workspace={id:uid(),user_id:uid(),role:'editor'}
    selected={id:campaign+'/'+session,campaign_id:campaign,campaign:'Crossing',name:'Arrival',revision:'6'}
    catalog={sessions:[selected]}
    const data={id:session,campaign_id:campaign,version:6,references:[],lines:[
        {id:row,time:'02:04',speaker:'Taylor',notes:[],source:'Foundry',foundry:true,text:'Check',
            event_details:{kind:'check',total:43,d20:13}}]}
    const doc={kind:'knowledge',id:uid(),title:'Lost map',text:'A scrap of paper',category:'Quest',
        status:'theory',visibility:'campaign',author:workspace.user_id,version:1,event_date:'1600-03-09',
        progress:'active',session,line:row,source_version:6,recipients:[]}
    const related={...doc,id:uid(),title:'The harbour',category:'Location',event_date:'1600-01-05',related:[doc.id]}
    const items=[doc,related]
    const annotation={kind:'flag',line:row,title:'Check speaker',revision:uid()}
    request=async(path,method='GET')=>{
        check(method==='GET','unexpected write')
        if(path===sessionPath()+'?view=true')return data
        if(path===sessionPath()+'/annotations?view=true')return {version:6,annotations:[annotation],reviewers:{[workspace.user_id]:'Taylor'}}
        if(path===materialsPath())return items
        if(path.startsWith(root()+'/members?'))return []
        if(path==='/account/settings')return {}
        if(path.startsWith('/collections/defaults?'))return {visibility:'private',clone:false,version:0,inherited:true}
        throw Error('Unexpected request')
    }
    tab='Knowledge'
    await draw()
    check(view.querySelector('article h1')?.textContent===doc.title,'Journal')
    await click('Board')
    check(view.querySelectorAll('.knowledge-tile').length===2,'Board')
    await click('Graph')
    check(view.querySelector('.knowledge-graph').textContent.includes(related.title),'Backlinks')
    const graph=()=>view.querySelector('.knowledge-graph')
    const centre=()=>graph().querySelector('.graph-hub strong').textContent
    check(graph().querySelectorAll('svg g').length===1 && graph().querySelector('.link-arrow'),'Directed link')
    await graph().querySelector('.graph-node:not(.graph-hub)').onclick()
    check(centre()===related.title && document.activeElement===view.querySelector('.graph-tools select'),'Graph navigation')
    await view.querySelector('.graph-tools [aria-label="Back"]').onclick()
    check(centre()===doc.title,'Return to graph centre')
    await click('List')
    check(graph().classList.contains('as-list')&&getComputedStyle(graph().querySelector('svg')).display==='none','List fallback')
    await click('List')
    const search=view.querySelector('.knowledge-nav input')
    search.value=doc.title
    search.oninput()
    check(!graph().textContent.includes(related.title)&&!graph().querySelector('svg g'),'Hidden graph neighbour')
    search.value=''
    search.oninput()
    const extra=Array.from({length:9},(_,i)=>({...related,id:uid(),title:'Pier '+i}))
    items.push(...extra)
    await draw()
    check(graph().querySelectorAll('.graph-node').length===9,'Bounded graph')
    await view.querySelector('.graph-pages [aria-label="Next page"]').onclick()
    check(centre()===doc.title && graph().querySelectorAll('.graph-node').length===3,'Graph paging')
    items.splice(2)
    await draw()
    check(!graph().textContent.includes('Pier 8'),'Revoked links after refresh')
    await click('Timeline')
    check(view.querySelector('.knowledge-moment strong').textContent===related.title,'Story order')
    const sort=view.querySelector('.knowledge-nav [aria-label="Newest first"]')
    check(sort?.title==='Newest first'&&sort.querySelector('svg'),'Timeline sort icon')
    sort.focus()
    await sort.onclick()
    check(document.activeElement===sort&&sort.getAttribute('aria-label')==='Oldest first','Timeline focus and label')
    check(view.querySelector('.knowledge-moment strong').textContent===doc.title,'Newest event first')
    await click('Foundry')
    check(view.querySelector('.event-result')?.textContent==='13 + 30 = 43','Kept face')
    check(view.querySelector('.shared-events').textContent.includes(doc.title),'Knowledge title')
    await click('New linked event')
    const selectors=[...$('draft').querySelectorAll('select')]
    check(selectors.some(field=>field.disabled&&field.value===row),'Exact citation')
    check(selectors.some(field=>field.value==='Event'),'Event category')
    check(!$('draft').querySelector('textarea').value,'No copied text')
    $('popup').close()
    await new Promise(resolve=>setTimeout(resolve,10))
    await click('Open in transcript')
    check(view.querySelector('.marker-list:last-child') && view.querySelector('.session-markers')?.textContent.includes(annotation.title),'Review Queue')
    check(!view.querySelector('article').textContent.includes('Edit'),'Read-only event')
    selected.access={copy:false}
    tab='Foundry'
    await draw()
    check(!view.textContent.includes(doc.title)&&!view.textContent.includes('New linked event'),'No copy grant')
})
