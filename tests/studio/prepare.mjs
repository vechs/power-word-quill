// Capture only the bundled synthetic campaign. No persistent browser profiles.
import {mkdir} from 'node:fs/promises'
import {setTimeout as delay} from 'node:timers/promises'
import {serve,activate,fill} from './portal-host.mjs'
import {withBrowser} from './browser.mjs'
import {withFirefox} from './firefox.mjs'
const out='dist/preparation'
await mkdir(out,{recursive:true})
for (const [name,launch] of [['chrome',withBrowser],['firefox',withFirefox]]) {
    await serve(null,url=>launch(url+'#pwq-demo',async host=>{
        const {wait,evaluate,capture,call}=host
        await wait('document.querySelectorAll("article").length===12 && document.querySelector("#pwq-loading")?.hidden')
        await activate(host,'Knowledge')
        await activate(host,'Prepare')
        await wait('document.querySelector(".prep-main")')
        await activate(host,'Next session')
        await fill(host,'Title','The midnight crossing')
        await fill(host,'Text',`When: 2027-02-07 19:30 +11:00
## Objectives
- [x] Trace the seal of the Lantern Guild
- [ ] Prepare the chart of Glass Harbour
- [ ] Follow the light to the old pier
## Attendance
- [x] Robin
- [x] Alex
- [ ] Sam
- [x] Drew`)
        await activate(host,'Save note')
        await wait('document.querySelector(".note-page")?.textContent.includes("Trace the seal")')
        await activate(host,'Knowledge')
        await activate(host,'Prepare')
        await wait('document.querySelector(".prep-summary")?.textContent.includes("3 / 4")')
        await delay(180)
        await capture(out+'/'+name+'-prepare.png')
        if(name==='chrome'){
            await call('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
            await delay(350)
            await capture(out+'/mobile-prepare.png')
            await call('Emulation.setDeviceMetricsOverride',{width:1360,height:850,deviceScaleFactor:1,mobile:false})
            await delay(300)
        }
        await activate(host,'Use as template')
        await wait(`(() => {
            const draft=document.querySelector('[role=dialog] textarea')?.value
            return draft?.includes('- [ ] Robin') && draft.includes('- [ ] Trace the seal')
                && !draft.includes('2027-02-07') && !draft.includes('- [x]')
        })()`)
        await activate(host,'Save note')
        await wait('document.querySelector(".note-page")?.textContent.includes("Trace the seal")')
        await activate(host,'Knowledge')
        await activate(host,'Prepare')
        await wait('document.querySelector(".prep-summary")?.textContent.includes("3 / 8")')
        await activate(host,'Statistics')
        await wait('document.querySelector(".prep-main")?.textContent.includes("Speaking time")')
        await capture(out+'/'+name+'-statistics.png')
        await activate(host,'Campaign recap')
        await wait('document.querySelectorAll(".prep-main .card").length>=9')
        await evaluate('document.querySelector(".prep-main .card button").click()')
        await wait('document.querySelector(".prep-summary").textContent.includes("1 / 12")')
        await capture(out+'/'+name+'-recap.png')
        if(name==='chrome'){
            await call('Emulation.setDeviceMetricsOverride',{width:390,height:844,deviceScaleFactor:1,mobile:true})
            await delay(350)
            await capture(out+'/mobile-recap.png')
        }
        await activate(host,'Create draft')
        await wait('document.querySelector("textarea")?.value.includes("·")')
    }))
}
