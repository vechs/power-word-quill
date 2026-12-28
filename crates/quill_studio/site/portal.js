// Browser APIs and the existing server controllers own I/O. Keep the Rust
// renderer mounted while the active account, route and authorised data change.
import init, {launch_portal, portal_update, portal_tick} from './quill_studio.js'
import {connectPortal} from './portal-controller.js'

const loading = document.getElementById('pwq-loading')
const fallback = new URL(location.href)
fallback.searchParams.set('classic','1')
const link = loading.querySelector('a')
if (link) link.href = fallback.href
function failed() {
    loading.hidden = false
    loading.firstChild.textContent = 'Unable to display this view. '
}
globalThis.studio_open = ok => {
    if (!ok) return failed()
    try {
        globalThis.pwqPortalAction = connectPortal(json => {
            try {
                portal_update(json)
                loading.hidden = true
            } catch { failed() }
        }, portal_tick)
    } catch { failed() }
}
init({module_or_path:document.getElementById('pwq-binary').href})
    .then(() => launch_portal()).catch(failed)
