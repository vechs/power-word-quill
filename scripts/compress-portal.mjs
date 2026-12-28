// Compress only the public assets consumed by the server manifest.
import {existsSync} from 'node:fs'
import {readFile, writeFile} from 'node:fs/promises'
import {join} from 'node:path'
import {brotliCompressSync, constants} from 'node:zlib'

const assets=['portal.js','drawable.js','account-host.js','notebook-host.js','session-host.js','microphone-io.js','portal.css','quill_studio.js','quill_studio_bg.wasm']
if(existsSync(join(process.argv[2],'graph-host.js')))assets.push('graph-host.js','quill_graph.js','quill_graph_bg.wasm')
for(const file of assets){
    const path=join(process.argv[2],file)
    const bytes=await readFile(path)
    await writeFile(path+'.br',brotliCompressSync(bytes,{params:{[constants.BROTLI_PARAM_QUALITY]:6}}))
}
