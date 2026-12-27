// Offline interchange only. No vault access, HTML evaluation, URL fetches,
// attachment reads, imported permissions or user-provided document IDs.
function transferCategories(){
    return [[tr('Session'),'Session'],[tr('Character'),'Character'],[tr('Monster'),'Monster'],
        [tr('Lore'),'Lore'],[tr('Location'),'Location'],[tr('Faction'),'Faction'],
        [tr('Item'),'Item'],[tr('Quest'),'Quest'],[tr('Timeline'),'Event']]
}
function validateTransfer({title,text,category}){
    const bytes=new TextEncoder()
    if(typeof title!=='string'||typeof text!=='string'||!title.trim()||!text.trim()||
        bytes.encode(title.trim()).length>240||bytes.encode(text).length>1048576||
        /[\u0000-\u001f]/.test(title)||/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/.test(text))
        throw Error(tr('Check the title and text size.'))
    return {title:title.trim(),text,category:transferCategories().some(([,key])=>key===category)?category:'Lore'}
}
async function readTransfer(file){
    if(!file||!file.size||file.size>2097152||!/[.](md|markdown|json)$/i.test(file.name))throw Error()
    let text=new TextDecoder('utf-8',{fatal:true}).decode(await file.arrayBuffer())
    if(/[.]json$/i.test(file.name))return validateTransfer(JSON.parse(text))
    text=text.replace(/\r\n?/g,'\n')
    let title=file.name.replace(/[.][^.]+$/,''), category
    // Only scalar title and category are recognised. Never interpret YAML
    // tags, resolve aliases, include front matter in uploads or follow links.
    if(text.startsWith('---\n')){
        const end=text.indexOf('\n---\n',3)
        if(end<0)throw Error()
        for(const line of text.slice(4,end).split('\n')){
            const match=/^(title|category):\s*(.+)$/.exec(line)
            if(!match)continue
            const value=match[2].startsWith('"')?JSON.parse(match[2]):match[2].trim()
            if(match[1]==='title')title=value
            else category=value
        }
        text=text.slice(end+5)
    }else if(text.startsWith('# ')){
        const line=text.indexOf('\n')
        if(line>2){
            title=text.slice(2,line)
            text=text.slice(line+1)
        }
    }
    return validateTransfer({title,text,category})
}
function reviewCollectionImport(valid,save,policy_epoch){
    if(!valid())return
    let turn=0
    const add=modal(tr('Import documents')+' · '+tr('My knowledge'),tr('Confirm'),async()=>{
        if(!current()||title.disabled)return false
        const value=validateTransfer({title:title.value,category:category.value,text:body.value})
        return save({action:'write',base:0,policy_epoch,...value})
    })
    const file=add(tr('Choose file…')+' · Markdown / Obsidian / JSON · 2 MiB')
    file.type='file'
    file.accept='.md,.markdown,.json'
    file.required=true
    const title=add(tr('Title')), category=add(tr('Category'),'Lore','select',transferCategories())
    const body=add(tr('Text'),'','textarea')
    title.required=body.required=true
    const submit=$('draft').querySelector('button.primary')
    const current=()=>valid()&&$('popup').open&&$('draft').contains(file)
    file.parentElement.after(el('p',tr('Private to your account')+' · '+tr('Only the reviewed title, category and text are sent to your account when you confirm.')))
    function prepare(value){
        submit.disabled=title.disabled=category.disabled=body.disabled=!value
        title.value=value?.title??''
        category.value=value?.category??'Lore'
        body.value=value?.text??''
    }
    prepare()
    file.onchange=async()=>{
        const ticket=++turn, chosen=file.files[0]
        prepare()
        $('problem').textContent=''
        if(!chosen)return
        try{
            const value=await readTransfer(chosen)
            if(current()&&ticket===turn)prepare(value)
        }catch{
            if(current()&&ticket===turn)$('problem').textContent=tr('Choose a valid UTF-8 Markdown or JSON file.')
        }
    }
}
function transferDocument({title,text,category},format){
    if(format==='json')return JSON.stringify({title,category,text},null,2)+'\n'
    if(format==='obsidian')return '---\ntitle: '+JSON.stringify(title)+'\ncategory: '+JSON.stringify(category)+'\n---\n'+text
    return '# '+title+'\n'+text
}
async function reviewCollectionExport(scope,item,valid){
    if(!valid())return
    const read=()=>request('/collections','POST',{...scope,action:'export',base:item.version,id:item.id})
    const reviewed=await read()
    if(!valid()||$('popup').open)return
    const add=modal(tr('Review export')+' · '+item.title,tr('Download'),async()=>{
        const current=()=>valid()&&$('popup').open&&$('draft').contains(format)
        if(!current())throw Error(tr('Your access to this entry changed.'))
        const choice=format.value
        const latest=await read()
        if(!current()||format.value!==choice)return false
        const output=transferDocument(latest,choice)
        if(output!==transferDocument(reviewed,choice))throw Error(tr('Your access to this entry changed.'))
        const data=new Blob([output],{type:choice==='json'?'application/json':'text/markdown;charset=utf-8'})
        const url=URL.createObjectURL(data)
        const name=latest.title.normalize('NFC').replace(/[^\p{L}\p{N} _-]/gu,'_').trim().slice(0,64)
        const link=el('a')
        link.href=url
        link.download='PWQ-'+(name||'entry')+(choice==='json'?'.json':'.md')
        link.click()
        setTimeout(()=>URL.revokeObjectURL(url),1500)
    })
    const format=add(tr('Export to File'),'md','select',[[tr('Markdown (.md)'),'md'],['Obsidian (.md)','obsidian'],['JSON (.json)','json']])
    const preview=add(tr('Reviewed text only'),'','textarea')
    preview.readOnly=true
    format.onchange=()=>{preview.value=transferDocument(reviewed,format.value)}
    format.onchange()
    preview.parentElement.before(el('small',tr('Check this page for links, email addresses, file paths or credentials. Remove private details before sharing.')))
}
