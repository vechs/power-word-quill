// Exercise the shipped browser controller with deliberately reordered fetches.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {test} from 'node:test'
import {runInNewContext} from 'node:vm'

const app=readFileSync(new URL('../../crates/quill_server/web/app.js',import.meta.url),'utf8')

function library() {
    const pending=[]
    const context={
        document:{getElementById:()=>({})},
        sessionStorage:{getItem:()=>null},
        fetch:()=>Promise.resolve({ok:false}),
        pending
    }
    const api=runInNewContext(app+`
        workspace={id:'workspace'}
        renderSessions=()=>{}
        draw=()=>{}
        request=()=>new Promise((resolve,reject)=>pending.push({resolve,reject}))
        ;({refresh, current:()=>selected?.revision})
    `,context)
    return {pending,...api}
}

for(const failure of [false,true]){
    test('late catalogue '+(failure?'failure':'success')+' leaves newer revision visible',async()=>{
        const {refresh,pending,current}=library()
        const first=refresh()
        const second=refresh()
        pending[1].resolve({sessions:[{id:'session',revision:2}]})
        await second
        if(failure)pending[0].reject(Error('offline'))
        else pending[0].resolve({sessions:[{id:'session',revision:1}]})
        await first
        assert.equal(current(),2)
    })
}

test('avatar initials and campaign ownership remain account and campaign specific',()=>{
    const {initials,role}=runInNewContext(app+`
        workspace={role:'viewer',owned_campaigns:['harbour'],campaign_roles:{forest:'player'}}
        ;({initials, role:(id,base)=>{
            selected={campaign_id:id}
            workspace.role=base
            return effectiveRole()
        }})
    `,{
        document:{getElementById:()=>({})},
        sessionStorage:{getItem:()=>null},
        fetch:()=>Promise.resolve({ok:false})
    })
    assert.equal(initials('robin.lark@example.test'),'RL')
    assert.equal(initials('robin'),'RO')
    assert.equal(initials('李.田@example.test'),'李田')
    assert.equal(initials('álvaro.élan'),'ÁÉ')
    assert.equal(role('forest','owner'),'player')
    assert.equal(role('harbour','viewer'),'owner')
    assert.equal(role('harbour','editor'),'owner')
    assert.equal(role('island','viewer'),'viewer')
})

test('campaign departure requires an explicit owner choice and deletion confirmation',async()=>{
    const submit={before(){},classList:{toggle(){}}}
    const fields=[]
    let save
    const sent=[]
    const open=runInNewContext(app+`
        workspace={id:'world',user_id:'self'}
        request=handler
        modal=form
        start=async()=>{}
        ;(()=>leaveCampaign('harbour','Harbour'))
    `,{
        document:{getElementById:()=>({querySelector:()=>submit,close(){}}),createElement:()=>({append(){}})},
        sessionStorage:{getItem:()=>null},fetch:()=>Promise.resolve({ok:false}),
        handler:async(path,method,data)=>{
            if(!method){
                assert.equal(path,'/workspaces/world/members?campaign_id=harbour')
                return [{user_id:'self',campaign_owner:true},{user_id:'other',name:'Robin'}]
            }
            sent.push({path,method,...data})
        },
        form:(_title,_label,handler)=>{
            save=handler
            return ()=>{
                const field={value:'',parentElement:{},focus(){}}
                fields.push(field)
                return field
            }
        }
    })
    await open()
    const [choice,confirmation]=fields
    assert.ok(submit.disabled && confirmation.parentElement.hidden)
    await assert.rejects(save(),/Choose a successor/)
    choice.value='delete'
    choice.onchange()
    assert.ok(submit.disabled && !confirmation.parentElement.hidden)
    await assert.rejects(save(),/Type DELETE/)
    assert.equal(sent.length,0)
    confirmation.value='DELETE'
    confirmation.oninput()
    assert.equal(submit.disabled,false)
    await save()
    assert.deepEqual(sent,[{path:'/workspaces/world/campaigns/harbour/leave',method:'POST',action:'delete',confirmation:'DELETE'}])
})
