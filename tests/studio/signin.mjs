// Use the real local provider discovery endpoint. Never navigate to an IdP.
import assert from 'node:assert/strict'
import {mkdir} from 'node:fs/promises'
import {withBrowser} from './browser.mjs'
import {withPreviews} from './portal-host.mjs'

const config={PWQ_PUBLIC_ORIGIN:'https://pwq.example',PWQ_OIDC_ISSUER:'https://sso.example'}
for(const name of ['GOOGLE','DISCORD','FACEBOOK','OIDC']){
    config['PWQ_'+name+'_CLIENT_ID']='synthetic'
    config['PWQ_'+name+'_CLIENT_SECRET']='synthetic'
}
const paths=process.env.PWQ_PORTAL_DIR?[process.env.PWQ_PORTAL_DIR]:['dist/hybrid','dist/portal']
for(const dir of paths){
    process.env.PWQ_PORTAL_DIR=dir
    await withPreviews(async url=>withBrowser(url,async ({wait,evaluate,capture,call})=>{
        await wait('document.querySelectorAll("form [data-provider]").length===5 && document.querySelector("form [data-signup]")')
        assert.deepEqual(await evaluate('[...document.querySelectorAll("form input")].map(e=>e.name)'),['username','password'])
        assert.deepEqual(await evaluate('[...document.querySelectorAll("form button")].map(e=>e.textContent)'),
            ['Sign in','Sign in with Google','Sign in with Discord','Sign in with Facebook','Single sign-on','QR login','Sign up'])
        await evaluate('document.querySelector("[data-signup] button").click()')
        await wait('document.querySelector("form [autocomplete=new-password]")')
        await evaluate('document.querySelector("form button[type=submit]").click()')
        await wait('document.querySelector("form label small") && document.querySelector("form h1").textContent==="Create account"')
        assert.equal(await evaluate('performance.getEntriesByType("resource").some(e=>e.name.endsWith("/register"))'),false)
        await evaluate('document.querySelector("[data-signup] button").click()')
        await wait('document.querySelector("form [autocomplete=current-password]")')
        await wait('[...document.querySelectorAll("form [data-provider]")].every(e=>performance.getEntriesByName(location.origin+"/login-"+e.dataset.provider+".svg").some(r=>r.decodedBodySize>0))')
        for(const width of [375,1280]){
            await call('Emulation.setDeviceMetricsOverride',{width,height:960,deviceScaleFactor:1,mobile:false})
            await wait('window.innerWidth==='+width)
            assert.ok(await evaluate('document.querySelector("form").scrollWidth<=document.querySelector("form").clientWidth'))
            if(process.argv.includes('--capture')){
                await mkdir('dist/review',{recursive:true})
                await evaluate('document.fonts.ready.then(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(true)))))')
                await capture('dist/review/'+dir.split('/').at(-1)+'-signin-'+width+'.png')
            }
        }
    }),config)
    console.log(dir,'provider sign-in passed')
}

// Browser discovery comes exclusively from complete, server-side configuration.
// QR authorization is independent of identity providers.
process.env.PWQ_PORTAL_DIR=paths[0]
for (const [env,expected] of [
    [{},['qr']],
    [{...config,PWQ_PUBLIC_ORIGIN:''},['qr']],
    [{...config,PWQ_GOOGLE_CLIENT_SECRET:'',PWQ_DISCORD_CLIENT_ID:' ',PWQ_OIDC_ISSUER:''},['facebook','qr']],
    [{...config,PWQ_OIDC_CLIENT_SECRET:'',PWQ_FACEBOOK_CLIENT_ID:''},['google','discord','qr']]
]) {
    await withPreviews(async url=>withBrowser(url,async ({wait,evaluate,capture})=>{
        await wait('document.querySelector("form [data-provider=qr]") && performance.getEntriesByType("resource").some(e=>e.name.endsWith("/browser/providers"))')
        const choices='[...document.querySelectorAll("form [data-provider]")].map(e=>e.dataset.provider)'
        await wait(choices+'.length>='+expected.length)
        assert.deepEqual(await evaluate(choices),expected)
        const discovery=await evaluate("performance.getEntriesByType('resource').find(e=>e.name.endsWith('/browser/providers')).name")
        const response=await fetch(discovery)
        assert.deepEqual((await response.json()).enabled.sort(),expected.filter(id=>id!=='qr').sort())
        if(!Object.keys(env).length && process.argv.includes('--capture')){
            await evaluate('document.fonts.ready.then(()=>true)')
            await capture('dist/review/server-signin-unconfigured.png')
        }
        assert.equal(await evaluate('!!document.querySelector("form [data-signup]")'),false)
    }),{...env,PWQ_REQUIRE_INVITATION:'true'})
}
console.log('Provider configuration and invite-only registration passed')

// No public request or real mail delivery. Exercise pre-login navigation with
// a configured loopback mail sink, including clearing the previous credentials.
await withPreviews(async url=>withBrowser(url,async ({wait,evaluate})=>{
    const button=label=>'[...document.querySelectorAll("form button")].find(e=>e.textContent==='+JSON.stringify(label)+')'
    const click=async label=>{
        await wait(button(label)+'!=null')
        await evaluate(button(label)+'.click()')
    }
    await click('Forgot password?')
    await click('I have a code')
    await wait('document.querySelector("form [autocomplete=one-time-code]")')
    assert.equal(await evaluate('document.querySelectorAll("form [autocomplete=new-password]").length'),2)
    await click('Back to sign in')
    await wait('document.querySelector("form [autocomplete=current-password]")')
    assert.equal(await evaluate('document.querySelectorAll("form [autocomplete=new-password]").length'),0)
    assert.equal(await evaluate('performance.getEntriesByType("resource").some(e=>e.name.includes("/recovery"))'),false)
}),{PWQ_PUBLIC_ORIGIN:'https://pwq.example', PWQ_SMTP_HOST:'127.0.0.1',
    PWQ_SMTP_FROM:'quill@example.org', PWQ_SMTP_SECURITY:'loopback', PWQ_SMTP_PORT:'2525'})
console.log('Recovery form navigation passed')
