import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const source=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')
const {cleanPng,illustrationLabel,noteProse,imageMarker}=runInNewContext(source+
    '\n;({cleanPng,illustrationLabel,noteProse,imageMarker})',{
        TextEncoder,sessionStorage:{getItem:()=>null},fetch:async()=>({ok:false}),
        document:{getElementById:()=>({}),createElement:tag=>({tag,children:[],append(...parts){this.children.push(...parts)}})}
    })

test('strip private chunks and reject malformed, huge or animated PNGs before decode',()=>{
    const png=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=','base64')
    const extra=name=>Buffer.concat([png.subarray(0,33),Buffer.from('\0\0\0\x03'+name+'abc\0\0\0\0'),png.subarray(33)])
    assert.deepEqual(Buffer.from(cleanPng(extra('tEXt'))),png)
    assert.deepEqual(Buffer.from(cleanPng(extra('tRNS'))),extra('tRNS'))
    const huge=Buffer.from(png)
    huge.writeUInt32BE(2049,16)
    for(const bad of [extra('acTL'),extra('IDAT').subarray(0,51),Buffer.alloc(524289),huge,png.subarray(0,-1),Buffer.from('<svg/>')])
        assert.throws(()=>cleanPng(bad),/valid static PNG/)
})

test('descriptions are nonempty, control-free and measured in UTF-8 bytes',()=>{
    assert.equal(illustrationLabel('  East pier  '),'East pier')
    assert.equal(illustrationLabel('港'.repeat(80)),'港'.repeat(80))
    for(const alt of ['  ','港'.repeat(81),'bad\nlabel','bad\u009flabel'])assert.throws(()=>illustrationLabel(alt),/UTF-8/)
})

test('resolve standalone markers from this entry once and append the remaining images in order',()=>{
    const images=[{id:'a'},{id:'b'},{id:'c'}]
    const seen=[]
    const body=noteProse(['- List',imageMarker('b'),imageMarker('b'),'Text '+imageMarker('a'),imageMarker('../private')].join('\n'),
        images,image=>{seen.push(image.id);return image})
    assert.deepEqual(seen,['b','a','c'])
    assert.equal(body.children[1],images[1])
    assert.equal(body.children[4].children[0],imageMarker('../private'))
})
