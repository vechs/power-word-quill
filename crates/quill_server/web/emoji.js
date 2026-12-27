// A single grapheme can contain multiple code points (families, flags, skin tones).
function systemEmoji(value) {
    if(!value || value.length>64 || /\u200d$/u.test(value))return false
    if(/^[#*0-9]/u.test(value))return /^[#*0-9]\ufe0f?\u20e3$/u.test(value)
    if(!/^\p{Emoji}[\p{Emoji}\p{Emoji_Component}]*$/u.test(value))return false
    return !Intl.Segmenter || [...new Intl.Segmenter().segment(value)].length===1
}

async function emojiPng(file) {
    if(!file || !['image/png','image/jpeg','image/webp'].includes(file.type) || file.size>4*1024*1024)
        throw Error(tr('Choose a PNG, JPEG or WebP up to 4 MB.'))
    const image=await createImageBitmap(file)
    try {
        const scale=Math.min(1,64/Math.max(image.width,image.height))
        const canvas=el('canvas')
        canvas.width=Math.max(1,Math.round(scale*image.width))
        canvas.height=Math.max(1,Math.round(scale*image.height))
        canvas.getContext('2d').drawImage(image,0,0,canvas.width,canvas.height)
        return canvas.toDataURL('image/png').split(',')[1]
    } finally {image.close()}
}

function emojiPicker(parent,path,valid,select,refresh) {
    const dialog=el('dialog',null,'emoji-picker')
    const manage=['owner','gm'].includes(effectiveRole())
    const close=()=>dialog.close()
    const alive=()=>dialog.open && valid()
    const error=el('small')
    error.setAttribute('role','alert')
    const heading=block(dialog)
    const dismiss=button('×',close)
    dismiss.setAttribute('aria-label',tr('Close'))
    dialog.setAttribute('aria-label',tr('Add reaction'))
    heading.append(el('h2',tr('Add reaction')),dismiss)
    const choose=value=>{
        if(!alive())return
        close()
        return select(value)
    }
    const input=el('input')
    input.placeholder=tr('Type or paste an emoji')
    input.setAttribute('aria-label',input.placeholder)
    input.autofocus=true
    const apply=button(tr('Add'),()=>{
        const value=input.value.trim()
        if(systemEmoji(value))return choose(value)
        error.textContent=tr('Choose one emoji.')
    },'primary')
    input.onkeydown=e=>{
        if(e.key==='Enter' && !e.isComposing){e.preventDefault();apply.click()}
    }
    block(dialog).append(input,apply)
    dialog.append(error)
    const custom=block(dialog,'campaign-emoji')
    const grid=block(dialog,'emoji-grid')
    // Common choices first. The system keyboard also supports all composed variants.
    const palette=new Set([...emojis,...'😊😍🥳🙏🤔🙌👏💯✨⚔🎲🐉🧙🪄🗺💡✅❌'])
    for(const [start,end] of [[0x1f600,0x1f64f],[0x1f300,0x1faff],[0x2300,0x2bff]]){
        for(let n=start;n<=end;n++){
            const symbol=String.fromCodePoint(n)
            if(/\p{Emoji_Presentation}/u.test(symbol) && !/\p{Emoji_Component}/u.test(symbol))palette.add(symbol)
        }
    }
    // One tab stop for the palette. Arrow keys follow the responsive grid.
    const symbols=Array.from(palette)
    const pages=block(dialog)
    const pageSize=60
    let offset=0
    function show(start){
        offset=start
        grid.replaceChildren()
        for(const symbol of symbols.slice(start,start+pageSize)){
            const tile=button(symbol,()=>choose(symbol))
            tile.tabIndex=grid.childElementCount?-1:0
            grid.append(tile)
        }
        grid.scrollTop=0
        previous.disabled=start===0
        next.disabled=start+pageSize>=symbols.length
        position.textContent=(start+1)+'–'+Math.min(start+pageSize,symbols.length)+' / '+symbols.length
    }
    const previous=actionIcon('previous',tr('Previous'),()=>show(offset-pageSize))
    const next=actionIcon('next',tr('Next'),()=>show(offset+pageSize))
    const position=el('small')
    position.setAttribute('aria-live','polite')
    pages.append(previous,position,next)
    grid.onkeydown=e=>{
        const cols=getComputedStyle(grid).gridTemplateColumns.split(' ').length
        const step={ArrowUp:-cols,ArrowDown:cols,ArrowRight:1,ArrowLeft:-1}[e.key]
        if(!step)return
        e.preventDefault()
        const target=grid.children[Array.from(grid.children).indexOf(e.target)+step]
        if(!target)return
        e.target.tabIndex=-1
        target.tabIndex=0
        target.focus()
    }
    show(0)
    let busy=false
    async function change(name,png) {
        if(!alive() || busy)return
        busy=true
        try {
            if(!png && !await ask(tr('Remove this emoji and its reactions from the campaign?')))return
            if(!alive())return
            await request(path+'/'+name,png?'PUT':'DELETE',png?{png}:undefined)
            if(valid())await refresh()
            if(alive()){
                await load()
                upload?.reset()
            }
        } catch(e){error.textContent=e.message}
        finally{busy=false}
    }
    async function load(){
        const list=await request(path)
        if(!alive())return
        custom.replaceChildren()
        if(!list.length)return
        custom.append(el('h3',tr('Campaign emoji')))
        const choices=block(custom)
        for(const {name,png} of list){
            const chip=block(choices,'emoji-chip')
            const symbol=':'+name+':'
            const b=button('',()=>choose(symbol))
            b.title=symbol
            b.append(emojiImage(symbol,png))
            chip.append(b)
            if(manage){
                const remove=button('×',()=>change(name))
                remove.setAttribute('aria-label',tr('Remove')+' '+symbol)
                chip.append(remove)
            }
        }
    }
    let upload
    if(manage){
        const details=el('details')
        upload=el('form','', 'row')
        const file=el('input'),name=el('input')
        file.type='file'
        file.accept='image/png,image/jpeg,image/webp'
        file.required=name.required=true
        file.setAttribute('aria-label',tr('Upload emoji'))
        name.placeholder=tr('Name')+' (a–z, 0–9, _, -)'
        name.setAttribute('aria-label',name.placeholder)
        name.maxLength=24
        name.pattern='[a-z0-9_\\-]{1,24}'
        upload.append(file,name,el('button',tr('Upload emoji'),'primary'))
        upload.onsubmit=async e=>{
            e.preventDefault()
            try {
                error.textContent=''
                const slug=name.value
                await change(slug,await emojiPng(file.files[0]))
            }catch(e){error.textContent=e.message}
        }
        details.append(el('summary',tr('Upload emoji')),upload)
        dialog.append(details)
    }
    document.body.append(dialog)
    parent.addEventListener('close',close)
    dialog.onclose=()=>{parent.removeEventListener('close',close);dialog.remove()}
    dialog.showModal()
    load().catch(e=>{error.textContent=e.message})
    return dialog
}

function emojiImage(symbol,png){
    const image=el('img',null,'emoji-image')
    image.alt=symbol
    image.src='data:image/png;base64,'+png
    return image
}
