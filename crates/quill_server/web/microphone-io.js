// One room clock, one draft per consenting participant. Only the staged WAV
// traverses the recording endpoint, after the participant explicitly shares it.
const RATE=16000, LIMIT=RATE*86400, CHUNK=4*1024*1024
export class Clock {
    sample(server, sent, received){
        const rtt=received-sent
        if(rtt<0||rtt>2000||!Number.isFinite(server))return
        if(this.best===undefined||rtt<=this.best||received-this.last>30000){
            this.offset=server-(sent+received)/2
            this.best=rtt
            this.last=received
        }
    }
    // Small rate corrections follow clock drift. A long interruption inserts
    // silence rather than shifting all subsequent speech earlier.
    align(samples, received){
        const end=Math.round((received+this.offset)*RATE/1000)
        if(!Number.isSafeInteger(end)||end>LIMIT)throw Error('Check the room clock.')
        const expected=end-samples.length
        const gap=this.frame===undefined?0:expected-this.frame
        const start=this.frame===undefined||gap>RATE*0.75?Math.max(0,expected):this.frame
        const adjust=Math.abs(gap)>RATE*0.75?0:Math.round(Math.max(-32,Math.min(32,gap/20)))
        const count=Math.max(1,samples.length+adjust)
        const pcm=new Int16Array(count)
        for(let i=0;i<count;i++){
            const at=i*samples.length/count, j=Math.floor(at)
            pcm[i]=Math.round(samples[j]+(at-j)*((samples[j+1]??samples[j])-samples[j]))
        }
        this.frame=start+count
        return {start,pcm}
    }
}

export function header(frames){
    if(!Number.isSafeInteger(frames)||frames<1||frames>LIMIT)throw Error('Invalid recording length.')
    const bytes=new Uint8Array(44), v=new DataView(bytes.buffer)
    for(const [at,text] of [[0,'RIFF'],[8,'WAVEfmt '],[36,'data']])bytes.set(new TextEncoder().encode(text),at)
    for(const [i,n] of [[4,36+frames*2],[16,16],[24,RATE],[28,RATE*2],[40,frames*2]])v.setUint32(i,n,true)
    for(const [i,n] of [[20,1],[22,1],[32,2],[34,16]])v.setUint16(i,n,true)
    return bytes
}

function database(){
    return new Promise((resolve,reject)=>{
        const job=indexedDB.open('pwq-microphone'+(globalThis.document?.body?.dataset?.base || ''),1)
        job.onupgradeneeded=()=>job.result.createObjectStore('pcm')
        job.onsuccess=()=>resolve(job.result)
        job.onerror=()=>reject(Error('Local storage is unavailable.'))
    })
}
function transaction(db,write,op){
    return new Promise((resolve,reject)=>{
        const tx=db.transaction('pcm',write?'readwrite':'readonly')
        const result=op(tx.objectStore('pcm'))
        tx.oncomplete=()=>resolve(result?.result)
        tx.onabort=()=>reject(Error('Draft storage failed. Check available space.'))
    })
}
async function expire(db){
    await transaction(db,true,store=>{
        const cursor=store.openCursor()
        cursor.onsuccess=()=>{
            const row=cursor.result
            if(!row)return
            const [id,n]=row.key
            if(n===-1 && row.value.expires<Date.now())store.delete(IDBKeyRange.bound([id,-1],[id,LIMIT]))
            row.continue([id,LIMIT+1])
        }
    })
}
const read=(db,id,n)=>transaction(db,false,store=>store.get([id,n]))
const erase=(db,id)=>transaction(db,true,store=>store.delete(IDBKeyRange.bound([id,-1],[id,LIMIT])))
const cryptoKey=secret=>crypto.subtle.importKey('raw',Uint8Array.from(atob(secret),v=>v.charCodeAt(0)),'AES-GCM',false,['encrypt','decrypt'])
const params=(iv,id,n,start)=>({name:'AES-GCM',iv,additionalData:new TextEncoder().encode([id,n,start].join('/'))})
async function save(db,key,id,n,block,meta,expires){
    const {pcm,start}=block
    const iv=crypto.getRandomValues(new Uint8Array(12))
    const bytes=await crypto.subtle.encrypt(params(iv,id,n,start),key,pcm)
    const next={expires,first:meta?.first??start,end:start+pcm.length,count:n+1,gaps:(meta?.gaps||0)+(n&&start>meta.end?1:0)}
    await transaction(db,true,store=>{
        store.add({iv,start,bytes},[id,n])
        store.put(next,[id,-1])
    })
    return next
}

// Generate deterministic chunk boundaries on retry, including initial padding.
// Only one output chunk and one decrypted block need to be in memory.
export async function* wav(meta,load){
    let frame=0
    yield header(meta.end)
    for(let i=0;i<meta.count;i++){
        const {start,pcm}=await load(i)
        if(!Number.isSafeInteger(start)||start<frame||start+pcm.byteLength/2>meta.end)throw Error('Invalid audio position.')
        while(frame<start){
            const n=Math.min(start-frame,CHUNK/2)
            yield new Uint8Array(n*2)
            frame+=n
        }
        yield new Uint8Array(pcm)
        frame+=pcm.byteLength/2
    }
    if(frame!==meta.end)throw Error('Incomplete local draft.')
}
export async function* chunks(source){
    let out=new Uint8Array(CHUNK), count=0
    for await(const data of source){
        for(let at=0;at<data.length;){
            const length=Math.min(out.length-count,data.length-at)
            out.set(data.subarray(at,at+length),count)
            at+=length
            count+=length
            if(count===CHUNK){
                yield out
                out=new Uint8Array(CHUNK)
                count=0
            }
        }
    }
    if(count)yield out.subarray(0,count)
}

// Shared media and encrypted draft primitives. Importing these helpers never
// opens a room, starts a microphone or invokes the classic interface.
export const draftIO = {RATE, database, expire, read, erase, cryptoKey, params, save, Clock, wav, chunks}
