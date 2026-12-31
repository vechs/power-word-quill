// Browser-only operations. Preserve the existing browser profile's private note store.
// Compare revisions in the same IndexedDB transaction as the write.
let timer, stopWatching
// A code never enters a Rust view, effect, history entry or storage. Give the
// controller a short window to recheck the revision and authorise one copy.
let pendingLink
export function handoutReceipt(data){
    if(typeof data?.id!=='string' || typeof data.code!=='string' || !/^[a-f0-9]{64}$/.test(data.code))return null
    const receipt={id:data.id,version:data.version,expires:data.expires}
    pendingLink={receipt,code:data.code}
    setTimeout(()=>{if(pendingLink?.receipt===receipt)pendingLink=undefined},5000)
    return receipt
}
export async function notebookEffect({kind,scope,change,tag,lease,wait,link},send){
    if(kind==='n:copy-handout'){
        let copied=false
        if(pendingLink && pendingLink.receipt.id===link){
            const {code}=pendingLink
            pendingLink=undefined
            try {
                const base=document.body.dataset.base || ''
                if(!isSecureContext || !document.hasFocus() || document.hidden)throw Error()
                await navigator.clipboard.writeText(location.origin+base+'/handout#'+code)
                copied=true
            } catch { /* Report only the outcome. Never surface clipboard errors. */ }
        }
        send(tag,copied?'ok':'failed')
        return
    }
    if(kind==='n:lease'){
        clearTimeout(timer)
        stopWatching?.()
        if (lease){
            const leave=()=>{ if(document.hidden) send('n:review:leave:'+lease,'') }
            document.addEventListener('visibilitychange',leave)
            stopWatching=()=>document.removeEventListener('visibilitychange',leave)
            if(document.hidden)queueMicrotask(leave)
            else if(wait)timer=setTimeout(()=>send('n:review:renew:'+lease,''),15000)
        }
        return
    }
    if(kind!=='n:local')return
    try {
        const db = await new Promise((resolve,reject)=>{
            const open=indexedDB.open('pwq-private-notes',1)
            open.onupgradeneeded=()=>open.result.createObjectStore('notes').createIndex('scope','scope')
            open.onsuccess=()=>resolve(open.result)
            open.onerror=()=>reject(open.error)
        })
        try {
            const notes=await new Promise((resolve,reject)=>{
                // The portal may start a create-only publication immediately
                // after oncomplete. Flush the destination reservation first.
                const tx=change ? db.transaction('notes','readwrite',{durability:'strict'}) : db.transaction('notes','readonly')
                const store=tx.objectStore('notes')
                const key=change && [scope,change.id]
                const read=change?store.get(key):store.index('scope').getAll(scope)
                let result=[]
                read.onsuccess=()=>{
                    if(!change){ result=read.result.map(row=>row.item);return }
                    if((read.result?.item.version||0)!==change.base){tx.abort();return}
                    if(change.item)store.put({scope,item:change.item},key)
                    else store.delete(key)
                }
                tx.oncomplete=()=>resolve(result)
                tx.onabort=()=>reject(tx.error)
            })
            send(tag,JSON.stringify(notes))
        } finally { db.close() }
    } catch { send('n:error','Private storage unavailable or the note changed. Reopen the notebook before saving.') }
}
