// Same-origin rendezvous only. Neither credentials nor invitations are sent
// to the worker. Link two tabs only when a single browser session responds.
const tabs=new Set()
self.onconnect=event=>{
    const tab=event.ports[0]
    tab.onmessage=({data,ports})=>{
        if(data==='leave'){tabs.delete(tab);return}
        if(data==='ready'){tabs.add(tab);return}
        if(data!=='find'||!ports[0])return
        const caller=ports[0],responses=[]
        const waiting=new Set(tabs)
        waiting.delete(tab)
        const timer=setTimeout(finish,700)
        function finish(){
            clearTimeout(timer)
            for(const port of waiting)tabs.delete(port)
            const selected=responses.length===1?responses[0]:null
            caller.postMessage('result',selected?[selected]:[])
            caller.close()
            for(const port of responses)if(port!==selected)port.close()
        }
        if(!waiting.size)return finish()
        for(const other of waiting){
            const {port1,port2}=new MessageChannel()
            port1.onmessage=({data})=>{
                if(!waiting.delete(other))return
                if(data)responses.push(port1)
                else{tabs.delete(other);port1.close()}
                if(!waiting.size)finish()
            }
            other.postMessage('check',[port2])
        }
    }
}
