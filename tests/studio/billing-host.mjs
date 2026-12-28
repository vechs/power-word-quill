// Exercise the host without credentials, network access, or a payment session.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
const source=await readFile(new URL('../../crates/quill_studio/site/account-host.js',import.meta.url))
globalThis.document={body:{dataset:{base:'/library'}}}
globalThis.addEventListener=()=>{}
let destination,requests=0,secret='fixture'
globalThis.location={origin:'https://quill.example',assign:url=>destination=url}
const {billingRequest,accountEffect}=await import('data:text/javascript;base64,'+source.toString('base64'))
let url='https://checkout.stripe.com/c/pay/fixture'
globalThis.fetch=async (path,options)=>{
    requests++
    assert.equal(path.origin,location.origin)
    assert.ok(['/library/cloud/portal','/library/cloud/checkout/Demo-3'].includes(path.pathname))
    assert.equal(options.headers.Authorization,'Bearer fixture')
    assert.equal(options.credentials,'omit')
    assert.equal(options.method,'POST')
    assert.equal(options.redirect,'error')
    assert.equal(options.mode,'same-origin')
    return {ok:true,json:async()=>({url})}
}
const results=[]
const send=(action,data)=>{
    assert.equal(action,'response')
    results.push(JSON.parse(data))
}
const request=(path,method='POST')=>billingRequest({id:1,path,method},()=>secret,send)
for(const path of ['//other.example','/checkout/../portal','/checkout/<x>','/checkout/user?x','/portal#private'])await request(path)
await request('/portal','GET')
assert.equal(requests,0)
await request('/checkout/Demo-3')
assert.equal(results.pop().data.url,url)
await accountEffect({kind:'a:plan-redirect',url},send)
assert.equal(destination,url)
url='https://billing.stripe.com/p/session/fixture'
await request('/portal')
assert.equal(results.pop().data.url,url)
for(url of ['https://billing.stripe.com.example.com/','https://user@checkout.stripe.com/','https://billing.stripe.com:9443','http://billing.stripe.com','javascript:alert(1)','blob:https://checkout.stripe.com/fixture']){
    await request('/portal')
    assert.deepEqual(results.pop(),{id:1,status:0})
    await assert.rejects(accountEffect({kind:'a:plan-redirect',url},send))
}
const before=results.length
const pending=request('/portal')
secret='changed'
await pending
assert.equal(results.length,before)
console.log('Managed billing prefix, credential isolation and redirect checks passed')
