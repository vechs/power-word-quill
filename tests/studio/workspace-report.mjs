// A self-contained review of synthetic renders. No live accounts or external assets.
import {readFile,writeFile} from 'node:fs/promises'
import {join} from 'node:path'
const desktop=process.env.PWQ_DESKTOP_CAPTURES || 'dist/desktop-parity'
const directory='dist/portal-parity'
const graph=process.argv.includes('--graph')
const previous=process.env.PWQ_PREVIOUS_CAPTURES
const screens=['Sessions','Journal','Board','Graph','Timeline','Notebook']
const images={}
async function add(name,path){
    const bytes=await readFile(path)
    if(bytes.toString('ascii',1,4)!=='PNG')throw Error('Expected a PNG at '+path)
    images[name]='data:image/png;base64,'+bytes.toString('base64')
}
for(const page of screens){
    const suffix=page.toLowerCase()+'.png'
    await add('Desktop'+page,join(desktop,'desktop-'+suffix))
    for(const host of ['Chrome','Firefox']){
        const file=host.toLowerCase()+'-hybrid-'+suffix
        await add(host+page,join(directory,file))
        if(graph && page==='Graph' || page==='Notebook'){
            await add('Full'+host+page,join(directory,host.toLowerCase()+'-portal-'+suffix))
        }
        if(previous){
            try {await add('Earlier'+host+page,join(previous,file))}
            catch(error){
                // Older collections predate Notebook.
                if(page!=='Notebook' || error.code!=='ENOENT')throw error
            }
        }
    }
}
const html=await readFile(new URL('workspace-report.html',import.meta.url),'utf8')
await writeFile(join(directory,graph?'graph.html':'workspaces.html'),html.replace('___CAPTURES___',JSON.stringify(images)))
