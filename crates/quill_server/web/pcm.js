// The silent output keeps the worklet scheduled without monitoring the microphone.
class Microphone extends AudioWorkletProcessor {
    constructor() {
        super()
        this.samples=new Int16Array(sampleRate)
        this.used=0
        this.port.onmessage=()=>{
            if(this.used)this.emit()
            this.done=true
            this.port.postMessage(null)
        }
    }
    emit(){
        const pcm=this.samples.slice(0,this.used)
        this.port.postMessage(pcm,[pcm.buffer])
        this.used=0
    }
    process(inputs){
        if(this.done)return false
        for(const sample of inputs[0]?.[0]||[]){
            this.samples[this.used++]=Math.round(Math.max(-1,Math.min(1,sample))*32767)
            if(this.used===this.samples.length)this.emit()
        }
        return true
    }
}
registerProcessor('pwq-microphone',Microphone)
