// Compress only the public assets consumed by the server manifest.
import {readFile, writeFile} from 'node:fs/promises'
import {join} from 'node:path'
import {brotliCompressSync, constants} from 'node:zlib'

for(const file of ['portal.js','drawable.js','account-host.js','notebook-host.js','session-host.js','microphone-io.js','portal.css','quill_studio.js','quill_studio_bg.wasm']){
    const path=join(process.argv[2],file)
    const bytes=await readFile(path)
    await writeFile(path+'.br',brotliCompressSync(bytes,{params:{[constants.BROTLI_PARAM_QUALITY]:6}}))
}
