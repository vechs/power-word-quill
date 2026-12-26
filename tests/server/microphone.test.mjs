import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'
import {Clock,header,chunks,wav} from '../../crates/quill_server/web/microphone.js'

test('room midpoint rejects poor samples and compensates slow drift and disconnects',()=>{
    const clock=new Clock()
    clock.sample(2000,0,4000)
    assert.equal(clock.offset,undefined)
    clock.sample(1200,100,300)
    let block=clock.align(new Int16Array(16000),1000)
    assert.equal(block.start,16000)
    assert.equal(block.pcm.length,16000)
    block=clock.align(new Int16Array(16000),2005)
    assert.ok(block.pcm.length>16000 && block.pcm.length<=16032)
    assert.equal(clock.align(new Int16Array(16000),5000).start,80000)
})
test('canonical WAV, deterministic resumable boundaries and exact silence',async()=>{
    const start=2**21
    const blocks=[{start,pcm:new Int16Array([10,11]).buffer},{start:start+4,pcm:new Int16Array([12]).buffer}]
    const source=()=>chunks(wav({end:start+5,count:2},i=>blocks[i]))
    const collect=async()=>{const out=[];for await(const part of source())out.push(part);return out}
    const parts=await collect()
    assert.equal(parts[0].length,4*1024*1024)
    assert.deepEqual(parts[1],(await collect())[1])
    assert.deepEqual(parts[0].slice(0,44),header(start+5))
    assert.equal(new DataView(parts[0].buffer).getUint32(24,true),16000)
    assert.deepEqual([...new Int16Array(parts[1].buffer,44,5)],[10,11,0,0,12])
    assert.throws(()=>header(0))
    await assert.rejects(async()=>{for await(const _ of wav({end:99,count:0},()=>{}))assert.ok(_)})
})
test('worklet flushes a partial second on stop and never plays microphone audio',()=>{
    const blocks=[]
    let Processor
    runInNewContext(readFileSync(new URL('../../crates/quill_server/web/pcm.js',import.meta.url),'utf8'),{
        sampleRate:16000,AudioWorkletProcessor:class{constructor(){this.port={postMessage:m=>blocks.push(m)}}},
        registerProcessor:(_,p)=>Processor=p
    })
    const processor=new Processor()
    processor.process([[new Float32Array(16001).fill(0.5)]])
    processor.port.onmessage()
    assert.deepEqual(blocks.map(b=>b?.length),[16000,1,undefined])
    assert.equal(blocks[0][0],16384)
    assert.equal(processor.process([]),false)
})
