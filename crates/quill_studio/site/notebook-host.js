// Storage only. Preserve the existing browser profile's private note store.
// Compare revisions in the same IndexedDB transaction as the write.
let timer, stopWatching
export async function notebookEffect({kind,scope,change,tag,lease,wait,shift},send){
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
    if(kind==='n:chord'){
        try {
            if(shift===undefined){
                const setting=localStorage.getItem('pwq.shiftSubmits')
                if(setting==='1')queueMicrotask(()=>send('n:thread:shift:shift',''))
            } else localStorage.setItem('pwq.shiftSubmits',shift?'1':'0')
        } catch { /* Browser preferences can be unavailable. */ }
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
                const tx=db.transaction('notes',change?'readwrite':'readonly')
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
