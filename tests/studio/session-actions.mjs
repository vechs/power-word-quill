// Synthetic tour checks for responsive controls. No authenticated service required.
import assert from 'node:assert/strict'
import {withBrowser} from './browser.mjs'
import {serve,activate} from './portal-host.mjs'
process.env.PWQ_PORTAL_DIR='dist/hybrid'
await serve(null,async demo=>withBrowser(demo,async host=>{
    const {evaluate,wait,call}=host
    await wait('document.querySelector("#pwq-reader form input[autocomplete=current-password]")')
    await evaluate(`(()=>{
        const f=document.querySelector('#pwq-reader form')
        f.elements.username.value='demo'
        f.elements.password.value='demo'
        f.requestSubmit()
    })()`)
    await wait('document.querySelector(".session-feed .turn")')
    const press=key=>evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:${JSON.stringify(key)},bubbles:true,cancelable:true}))`)
    await evaluate('document.activeElement.blur()')
    assert.equal(await press('ArrowDown'),false)
    await wait('document.activeElement===document.querySelectorAll("[data-turn-start]")[1]')
    assert.equal(await press('ArrowUp'),false)
    await wait('document.activeElement===document.querySelector("[data-turn-start]")')
    for(const [key,index] of [['s',0],['a',1]]){
        assert.equal(await press(key),false)
        await wait(`document.activeElement===document.querySelectorAll('[role="dialog"] input')[${index}]`)
        assert.equal(await press('c'),true)
        await activate(host,'Close')
        await wait('!document.querySelector("[role=dialog]")')
    }
    const firstURL=await evaluate('location.href')
    await evaluate('document.querySelector("#pwq-skip:not([hidden])").click()')
    assert.ok(await evaluate("document.activeElement.contains(document.querySelector('.session-feed')) && document.activeElement.closest('main') !== null"))
    assert.equal(await evaluate('location.href'),firstURL)
    const resize=width=>call('Emulation.setDeviceMetricsOverride',{width,height:844,deviceScaleFactor:1,mobile:false})
    await resize(1280)
    await wait("document.querySelector('.session-extras button').offsetWidth>0")
    for(const width of [320,390]){
        await resize(width)
        await wait("document.querySelector('.open-find').offsetWidth>0")
        assert.equal(await evaluate("document.querySelector('.session-toolbar').offsetHeight<75"),true)
        assert.equal(await evaluate("document.querySelector('.session-feed .open-actions').offsetWidth>=44"),true)
        await evaluate("document.querySelector('.open-find').click()")
        await wait("document.activeElement.matches('.session-find') && document.activeElement.offsetWidth>100")
        await evaluate("document.querySelector('.transcript-actions .open-actions').click()")
        await wait("document.querySelector('.session-extras:popover-open button')?.offsetHeight>=44")
        await activate(host,'Session tools')
        await wait("document.querySelector('.session-tools[aria-modal]') && document.querySelector('.session-feed').inert")
        assert.ok(await evaluate('document.querySelector("#pwq-skip").hidden'))
        await evaluate("document.querySelector('.tools-close').click()")
        await wait("!document.querySelector('.session-tools')")
        await evaluate("document.querySelector('#pwq-reader').scrollTop=290")
        await evaluate("document.querySelector('.turn .line-edit').click()")
        await wait("document.querySelector('[role=dialog]')")
        await activate(host,'Close')
        await wait("document.querySelector('.turn .line-edit')")
        assert.equal(await evaluate("document.querySelector('#pwq-reader').scrollTop"),290)
    }
}))
