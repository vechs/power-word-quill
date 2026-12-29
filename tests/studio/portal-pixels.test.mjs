import assert from 'node:assert/strict'
import test from 'node:test'
import {drift} from './portal-pixels.mjs'

const view={width:100,height:100,panel:[100,4900],paper:[3000,0],sidebar:[1000,0],ink:[200,300],accent:[50,0]}

test('comparing ink position tolerates different font rasterisation',()=>{
    assert.deepEqual(drift(view,{...view,ink:[250,320]}),[])
})

test('losing a colour, removing content or moving panels fails parity',()=>{
    assert.match(drift(view,{...view,accent:[0,0]}).join(),/accent absent/)
    assert.match(drift(view,{...view,ink:[60,90]}).join(),/ink density/)
    assert.match(drift(view,{...view,panel:[4900,100]}).join(),/panel displaced/)
    assert.match(drift(view,{...view,paper:[1900,0]}).join(),/paper coverage/)
})

test('browser skins use the Rust palette and shared icon masks',async()=>{
    const {readFile}=await import('node:fs/promises')
    for(const name of ['portal','hybrid','graph','journal','board','timeline','sessions-toolbar','sessions-tools','sessions-rows','preferences','preferences-theme','preferences-controls','accounts','notebook','campaign']){
        const css=await readFile(new URL('../../crates/quill_studio/site/'+name+'.css',import.meta.url),'utf8')
        assert.doesNotMatch(css,/#(?:[a-f\d]{3,4}|[a-f\d]{6}|[a-f\d]{8})\b|\b(?:rgba?|hsla?)\(|data:image/i,
            'Define colours and icons in quill_design instead of '+name+'.css')
    }
})

test('closed Sessions tools do not hide a regression that adds an entire sidebar',()=>{
    const closed={...view,sidebar:[0,0]}
    assert.deepEqual(drift(closed,{...closed,sidebar:[2,1]}),[])
    assert.match(drift(closed,view).join(),/sidebar/)
})
