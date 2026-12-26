import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {test} from 'node:test'

const read = file=>readFile(new URL('../../crates/'+file,import.meta.url),'utf8')
const site = file=>read('quill_web/site/'+file)
const html = await site('index.html')
const scripts = (await Promise.all(['reader','editor','find','speech','text'].map(name=>site(name+'.js')))).join('\n')
const keys = new Set([
    ...Array.from(html.matchAll(/data-tr[^>]*>([^<]+)</g),m=>m[1]),
    ...Array.from(scripts.matchAll(/(?:tr|status|button|report)\("([^"]+)"/g),m=>m[1]),
    ...Array.from(scripts.matchAll(/const (?:\w+Error|unavailable) = "([^"]+)"/g),m=>m[1]),
    ...Array.from((await read('quill_web/src/search.rs')).matchAll(/(?:SyntaxError::\w+ => |return Err\()"([^"]+)"/g),m=>m[1]),
    'In Character','Out of Character','Narration','Rules','Table Talk','Unclassified','Discard draft',
    'Click for decoder alternatives.','No alternatives recorded. Click to edit.',
    'Open a session JSONL file to read and edit it locally.','No matches'
])

test('browser controls, dialogs and search messages have translations and matching placeholders',async()=>{
    for(const locale of ['en','de','es','fr','ja','ko','zh-CN']){
        const words=JSON.parse(await read('quill/locales/'+locale+'.json'))
        for(const key of keys){
            assert.ok(Object.hasOwn(words,key) && words[key].trim(),locale+' missing '+key)
            const variables=s=>s.match(/{\w+}/g)?.sort()
            assert.deepEqual(variables(words[key]),variables(key),locale+' placeholders in '+key)
        }
    }
})
