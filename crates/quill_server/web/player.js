// Keep the existing media element responsible for streaming and seeking.
// No waveform decoding or background audio fetches are needed for the toolbar.
function playbackBar(audio, tr) {
    const make = (tag, cls) => {
        const node = document.createElement(tag)
        node.className = cls
        return node
    }
    const label = (node, text) => {
        node.title = text
        node.setAttribute('aria-label', text)
    }
    const button = (cls, text, action) => {
        const node = make('button', cls)
        node.type = 'button'
        label(node, text)
        node.onclick = action
        return node
    }
    const slider = (cls, text, step) => {
        const node = make('input', cls)
        node.type = 'range'
        node.min = 0
        node.max = 1
        node.step = step
        label(node, text)
        return node
    }
    const clock = value => {
        if (!Number.isFinite(value)) return '–:––'
        const sec = Math.floor(value), hours = Math.floor(sec / 3600)
        const pad = n => String(n).padStart(2,'0')
        return (hours ? hours + ':' : '') + pad(Math.floor(sec / 60) % 60) + ':' + pad(sec % 60)
    }
    const symbol = (button, path) => {
        const ns='http://www.w3.org/2000/svg'
        const icon = document.createElementNS(ns,'svg')
        icon.setAttribute('viewBox','0 0 24 24')
        icon.setAttribute('aria-hidden','true')
        const shape = document.createElementNS(ns,'path')
        shape.setAttribute('d',path)
        icon.append(shape)
        button.replaceChildren(icon)
    }
    const bar = make('div','pwq-player')
    bar.setAttribute('role','group')
    label(bar,tr('Recording'))
    audio.controls = false
    const play = button('pwq-play',tr('Play recording'),async () => {
        if (!audio.paused) return audio.pause()
        try { await audio.play() }
        catch (error) {
            if (error.name !== 'AbortError') failure()
        }
    })
    const start = make('span','pwq-clock'), end = make('span','pwq-clock')
    const seek = slider('pwq-seek',tr('Recording position'),0.1)
    seek.oninput = () => { if (!seek.disabled) audio.currentTime = seek.valueAsNumber }
    const speed = make('div','pwq-speed')
    const rates = [0.25,0.5,0.75,1,1.25,1.5,1.75,2,2.5,3,4,5,6,7,8]
    function change(rate) {
        if (rate) audio.defaultPlaybackRate = audio.playbackRate = rate
    }
    const slower = button('',tr('Slower'),()=>change(rates.findLast(n=>n < audio.playbackRate)))
    const rate = button('',tr('Reset playback speed'),()=>change(1))
    const faster = button('',tr('Faster'),()=>change(rates.find(n=>n>audio.playbackRate)))
    slower.textContent = '−'
    faster.textContent = '+'
    speed.append(slower,rate,faster)
    const sound = make('div','pwq-sound')
    const mute = button('',tr('Muted'),()=>{
        if (audio.volume===0) { audio.volume=1; audio.muted=false }
        else audio.muted = !audio.muted
    })
    mute.setAttribute('aria-pressed','false')
    const volume = slider('pwq-volume',tr('{name} volume').replace('{name}',tr('Recording')),0.01)
    volume.oninput = () => { audio.volume=volume.valueAsNumber; audio.muted=false }
    sound.append(mute,volume)
    const error = make('span','pwq-error')
    error.setAttribute('role','status')
    function failure() { error.textContent = tr('No audio recording is available for this entry.') }
    function timing() {
        const known = Number.isFinite(audio.duration) && audio.duration > 0
        seek.disabled = !known
        seek.max = known ? audio.duration : 1
        seek.value = known ? audio.currentTime : 0
        start.textContent = clock(audio.currentTime)
        end.textContent = clock(audio.duration)
        seek.setAttribute('aria-valuetext',start.textContent+' / '+end.textContent)
        seek.style.setProperty('--fill', (100 * seek.valueAsNumber / Number(seek.max))+'%')
    }
    function state() {
        play.disabled = !audio.getAttribute('src')
        label(play, audio.paused ? tr('Play recording') : tr('Pause recording'))
        symbol(play,audio.paused?'M6 3L21 12 6 21Z':'M5 4H10V20H5ZM14 4H19V20H14Z')
        if (!audio.error) error.textContent=''
    }
    function speedChanged() {
        rate.textContent=audio.playbackRate+'×'
        slower.disabled=audio.playbackRate<=rates[0]
        faster.disabled=audio.playbackRate>=rates.at(-1)
    }
    function volumeChanged() {
        const silent = audio.muted || audio.volume===0
        mute.setAttribute('aria-pressed',String(silent))
        symbol(mute,'M2 9H6L12 4V20L6 15H2Z '+(silent?'M16 9L22 15M16 15L22 9':'M16 8Q20 12 16 16M19 5Q26 12 19 19'))
        volume.value=silent ? 0 : audio.volume
        volume.setAttribute('aria-valuetext',Math.round(volume.valueAsNumber*100)+'%')
        volume.style.setProperty('--fill',(100*volume.valueAsNumber)+'%')
    }
    for(const name of ['play','pause','ended','emptied','loadstart','playing']) audio.addEventListener(name,state)
    for(const name of ['durationchange','timeupdate','seeking','loadedmetadata','emptied']) audio.addEventListener(name,timing)
    audio.addEventListener('error',failure)
    audio.addEventListener('volumechange',volumeChanged)
    audio.addEventListener('ratechange',speedChanged)
    // A preload="none" source may not emit loadstart until Play is pressed.
    new MutationObserver(state).observe(audio,{attributes:true,attributeFilter:['src']})
    state(); timing(); speedChanged(); volumeChanged()
    bar.append(audio,play,start,seek,end,speed,sound,error)
    return bar
}
