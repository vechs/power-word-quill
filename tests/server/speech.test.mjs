// Exercise the actual Jobs UI with synthetic speech, no browser or microphone.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const app=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')
function node(tag) {
    return {
        tag, isConnected:true,children:[],attributes:{},classList:{toggle(){}},
        append(...items){this.children.push(...items)},
        insertBefore(item,before){this.children.splice(before ? this.children.indexOf(before) : this.children.length,0,item)},
        replaceChildren(...items){this.children=items},
        setAttribute(name,value){this.attributes[name]=value},
        play(){this.plays=(this.plays??0)+1},
        pause(){this.paused=true},
        removeAttribute(name){delete this[name]}
    }
}
function review(current_audio=true,grant=Promise.resolve()){
    const panel=node('section'), calls=[]
    const api=runInNewContext(app+`
        request=send
        ;({reviewSpeech,speechTime})
    `,{
        playbackBar:audio=>audio,
        document:{getElementById:()=>({}),createElement:node,createElementNS:(_,tag)=>node(tag)},
        sessionStorage:{getItem:()=>null},
        URL,fetch:()=>Promise.resolve({ok:false}),
        send:async(...args)=>{calls.push(args); await grant}
    })
    assert.equal(api.speechTime(43512345),'12:05:12')
    const segments=Array.from({length:16},(_,i)=>({
        start_ms:i*1000,text:'Docked',words:[{start_ms:i*1000+250,text:'Docked',confidence:i===15?0.41:null}]
    }))
    const close=api.reviewSpeech(panel,'/session',{segments,track:'speaker',upload_id:'original',current_audio})
    const [audio,controls,,status,rows]=panel.children
    return {audio,calls,controls,status,rows,close}
}

test('review pages, filters, seeks the original upload and never writes to a transcript',async()=>{
    const {audio,calls,controls,status,rows,close}=review()
    const [previous,count,next,filter]=controls.children
    assert.equal(previous.disabled,true)
    assert.equal(count.textContent,'1–15 of 16')
    assert.equal(rows.children[0].children[1].children[0].title,'Docked · No confidence estimate · 00:00:00')
    await next.onclick()
    assert.equal(count.textContent,'16–16 of 16')
    await filter.onclick()
    assert.equal(count.textContent,'1–1 of 1')
    const [stamp,phrase]=rows.children[0].children
    await stamp.onclick()
    assert.equal(audio.src,'/api/v1/session/audio/speaker?upload_id=original')
    assert.equal(audio.currentTime,15)
    const word=phrase.children[0]
    assert.equal(word.className,'speech-word uncertain')
    await word.onclick()
    assert.equal(status.textContent,'Docked · 41% confidence · 00:00:15')
    assert.equal(audio.currentTime,15.25)
    assert.equal(audio.plays,2)
    assert.deepEqual(calls,[['/session/audio/speaker/listen','POST']])
    close()
    assert.equal(audio.paused,true)
    assert.equal(audio.src,undefined)
})

test('a replaced recording can no longer be played from a worker result',async()=>{
    const {rows,status,calls}=review(false)
    const [stamp,phrase]=rows.children[0].children
    assert.equal(stamp.disabled,true)
    await phrase.children[0].onclick()
    assert.equal(status.textContent,'Docked · No confidence estimate · 00:00:00')
    assert.deepEqual(calls,[])
})

test('closing a review cancels pending playback',async()=>{
    let resolve
    const promise=new Promise(done=>resolve=done)
    const {rows,calls,close,audio}=review(true,promise)
    const playing=rows.children[0].children[0].onclick()
    await Promise.resolve()
    assert.equal(calls.length,1)
    close()
    resolve()
    await playing
    assert.equal(audio.src,undefined)
    assert.equal(audio.plays,undefined)
})

test('targeted speech requests use millisecond ranges and local scheduling without leaking hidden fields',()=>{
    const spec=runInNewContext(app+'\n;jobSpec',{
        document:{getElementById:()=>({})},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false})
    })
    const track={track:'speaker',upload_id:'original'},date='2027-01-02T03:04'
    const speech=spec('rewhisper',7,track,'private','turbo','gpu','0.55','3',date)
    assert.deepEqual({...speech},{kind:'rewhisper',version:7,...track,start_ms:550,end_ms:3000,
        model:'turbo',compute:'gpu',not_before_ms:new Date(date).getTime()})
    assert.deepEqual({...spec('llm',7,track,'prompt','turbo','gpu','1','3','')},{kind:'llm',version:7,prompt:'prompt'})
    assert.throws(()=>spec('whisper',7,track,'','','','10','2',''))
})

function comparison(send){
    return runInNewContext(app+`
        request=send
        ;({comparableSpeech,reviewSpeech,speechDifferences})
    `,{
        playbackBar:audio=>audio,
        document:{getElementById:()=>({}),createElement:node,createElementNS:(_,tag)=>node(tag)},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false}),
        URL,send
    })
}
const base={id:'first',kind:'whisper',track:'speaker',upload_id:'original',version:3,
    status:'completed',has_speech:true,start_ms:1000,end_ms:2000,current_audio:true}
const other={...base,id:'second',model:'medium',kind:'rewhisper',start_ms:null,end_ms:null}
const span=(start_ms,end_ms,text,confidence)=>({start_ms,end_ms,text,confidence})
const before={...span(1000,2000,'The fairy'),words:[span(1000,1300,'The'),span(1300,2000,'fairy',.35)]}
const after={...span(1020,1990,'The ferry'),words:[span(1020,1330,'The'),span(1330,1990,'ferry',.93)]}

test('comparison requires a different completed job on overlapping audio in the same revision',()=>{
    const {comparableSpeech}=comparison()
    assert.equal(comparableSpeech(base,other),true)
    for(const change of [{id:base.id},{track:'microphone'},{version:4},{upload_id:'new'},{has_speech:false},
        {status:'running'},{start_ms:2000,end_ms:4000},{start_ms:0,end_ms:1000}]){
        assert.equal(comparableSpeech(base,{...other,...change}),false)
    }
})

test('word comparison tolerates jitter but rejects ties, overlaps and missing time spans',()=>{
    const {speechDifferences}=comparison()
    const match=speechDifferences([before],[after])
    assert.equal(match.compared,2)
    assert.equal(match.differences.size,1)
    assert.equal(match.differences.get(before)[0][1].text,'ferry')
    const ambiguous=[span(1300,1650,'fer'),span(1650,2000,'ry')]
    for(const words of [ambiguous,[span(1300,1300,'untimed')],[span(1200,1950,'ferry'),span(1400,1700,'overlap')]]){
        assert.equal(speechDifferences([before],[{...after,words}]).compared,0)
    }
    assert.equal(speechDifferences([{...before,words:[]}],[{...after,words:[]}]).compared,1)
    assert.equal(speechDifferences([before],[{...after,words:[]}]).compared,0)
})

test('explicit comparison reads one job and plays a different word without rewriting either result',async()=>{
    const calls=[]
    const {reviewSpeech}=comparison(async(...args)=>{
        calls.push(args)
        if(args.length===1)return {...other,segments:[after]}
    })
    const panel=node('section')
    const close=reviewSpeech(panel,'/session',{...base,segments:[before]},[other])
    const [audio,controls,,status,rows]=panel.children
    const [,count,,,selector,differences]=controls.children
    assert.equal(calls.length,0)
    selector.selectedIndex=1
    await selector.onchange()
    assert.match(status.textContent,/Compared 2 matching time spans/)
    assert.equal(differences.hidden,false)
    await differences.onclick()
    assert.equal(count.textContent,'1–1 of 1')
    const [left,,right]=rows.children[0].children[1].children.at(-1).children
    assert.equal(left.textContent,'fairy · 35% confidence')
    assert.equal(right.textContent,'ferry · 93% confidence')
    await right.onclick()
    assert.equal(audio.currentTime,1.33)
    assert.deepEqual(calls,[['/session/jobs/second'],['/session/audio/speaker/listen','POST']])
    close()
})

test('stale comparisons cannot appear after closing, changing selection or receiving a different revision',async()=>{
    let resolve
    const {reviewSpeech}=comparison(()=>new Promise(done=>resolve=done))
    for(const mode of ['closed','cleared','stale']){
        const panel=node('section')
        const close=reviewSpeech(panel,'/session',{...base,segments:[before]},[other])
        const [,controls,,status]=panel.children
        const [,,,,selector,differences]=controls.children
        selector.selectedIndex=1
        const pending=selector.onchange()
        if(mode==='closed')close()
        if(mode==='cleared'){
            selector.selectedIndex=0
            await selector.onchange()
        }
        resolve({...other,segments:[after],version:mode==='stale'?8:3})
        await pending
        assert.equal(differences.hidden,true)
        if(mode==='stale')assert.match(status.textContent,/unavailable/)
    }
})

function results(deliver,clock={}){
    return runInNewContext(app+`
        request=deliver
        workspace={role:'editor'}
        ;({jobs,fullResult,jobHint,scheduleJobCheck})
    `,{
        playbackBar:audio=>audio,
        document:{getElementById:()=>({}),createElement:node,createElementNS:(_,tag)=>node(tag)},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false}),
        navigator:{onLine:false}, ...clock,
        AbortController,deliver
    })
}

test('job refresh replaces a pending check and stops when offline',()=>{
    const pending=new Map()
    const navigator={onLine:true}
    const {scheduleJobCheck}=results(()=>{},{
        navigator,
        setTimeout(fn,delay){pending.set(fn,delay); return fn},
        clearTimeout(fn){pending.delete(fn)}
    })
    const schedule=history=>scheduleJobCheck(history,()=>true,async()=>{})
    schedule([])
    assert.deepEqual([...pending.values()],[60000])
    schedule([{status:'running'}])
    assert.deepEqual([...pending.values()],[5000])
    schedule([{status:'queued',queue_state:'scheduled',check_after_ms:1500}])
    assert.deepEqual([...pending.values()],[1750])
    navigator.onLine=false
    schedule([])
    assert.equal(pending.size,0)
})

test('jobs for editors without audio access fetch only their own summary until a result is explicitly opened',async()=>{
    const calls=[]
    const language={...base,kind:'llm',track:null,upload_id:null,has_speech:false}
    const {jobs}=results(async path=>{
        calls.push(path)
        if(path==='/session/jobs?summary=true')return [language]
        if(path==='/session/jobs/first?result=true')return {...language,result:'<a>Actual result</a>'}
        throw Error('Unexpected request')
    })
    const page=node('div')
    await jobs(page,'/session',3,{audio:false})
    assert.deepEqual(calls,['/session/jobs?summary=true'])
    const details=page.children.at(-1).children[0].children.find(n=>n.tag==='details')
    const body=details.children[1]
    details.open=true
    await details.ontoggle()
    assert.equal(body.textContent,'<a>Actual result</a>')
    assert.equal(calls.length,2)
    details.open=false
    await details.ontoggle()
    assert.equal(body.textContent,'')
})

test('a closed, stale or mismatched result cannot populate a reopened disclosure',async()=>{
    const pending=[]
    const {fullResult}=results((path,method,body,{signal})=>new Promise(resolve=>pending.push({resolve,signal})))
    const card=node('article')
    fullResult(card,'/session',base)
    const [details]=card.children
    const body=details.children[1]
    details.open=true
    const first=details.ontoggle()
    details.open=false
    await details.ontoggle()
    assert.ok(pending[0].signal.aborted)
    details.open=true
    const second=details.ontoggle()
    pending[1].resolve({...base,version:4,result:'other result'})
    await second
    assert.match(body.textContent,/unavailable/)
    pending[0].resolve({...base,result:'late'})
    await first
    assert.match(body.textContent,/unavailable/)
    details.open=false
    await details.ontoggle()
    details.open=true
    const retry=details.ontoggle()
    pending[2].resolve({...base,result:'current result'})
    await retry
    assert.equal(body.textContent,'current result')
})

test('queue hints explain worker interruptions without replaying prompts',()=>{
    const {jobHint}=results()
    const interrupted={queue_state:'expired',attempts:2,kind:'rewhisper'}
    assert.equal(jobHint({}),'')
    assert.equal(jobHint({queue_state:'scheduled'}),'')
    assert.match(jobHint({queue_state:'waiting'}),/compatible worker/)
    assert.match(jobHint(interrupted),/retry this recording/)
    assert.match(jobHint({...interrupted,attempts:3}),/exhausted/)
    assert.match(jobHint({...interrupted,kind:'llm'}),/new prompt/)
})
