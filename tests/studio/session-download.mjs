// Exercise the actual download boundary without writing files or opening a window.
import assert from 'node:assert/strict'
globalThis.addEventListener = () => {}
const {sessionEffect} = await import('../../crates/quill_studio/site/session-host.js')

const clicked = []
globalThis.document = {
    createElement(tag) {
        assert.equal(tag,'a')
        return { click() { clicked.push(this) } }
    }
}
const timers = []
globalThis.setTimeout = (callback, delay) => {
    assert.equal(delay, 30000)
    timers.push(callback)
}
const data = 'A bell rang at midnight.'
const formats = {txt:'text/plain',md:'text/markdown',html:'text/html',vtt:'text/vtt',srt:'application/x-subrip',csv:'text/csv'}
for (const [ext,mime] of Object.entries(formats)) {
    await sessionEffect({kind:'s:download',ext,data})
    const link = clicked.pop()
    assert.equal(link.download,'PWQ-transcript.'+ext)
    const response = await fetch(link.href)
    assert.equal(response.headers.get('content-type'),mime+';charset=utf-8')
    assert.equal(await response.text(),data)
    timers.pop()()
    await assert.rejects(fetch(link.href))
}
for (const ext of ['exe','constructor','__proto__']) {
    await sessionEffect({kind:'s:download',ext,data})
}
assert.equal(clicked.length,0)
