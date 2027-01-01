"""Native password, mobile consent, one-use grants and a private HTTPS OIDC issuer."""
import base64
import datetime
import hashlib
import http.client
from http.server import BaseHTTPRequestHandler, HTTPServer
import ipaddress
import json
from pathlib import Path
import secrets
import ssl
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlencode, urlparse

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding, rsa

import media
from accounts import api


def b64(value):
    return base64.urlsafe_b64encode(value).decode().rstrip("=")


def challenge(verifier):
    return b64(hashlib.sha256(verifier.encode()).digest())


class Identity(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, data):
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        payload = json.dumps(data).encode()
        self.send_header('Content-Length', str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        origin = self.server.issuer
        if self.path == '/.well-known/openid-configuration':
            self.reply(dict(issuer=origin, authorization_endpoint=origin+'/authorize',
                            **self.server.metadata,
                            token_endpoint=origin+'/token', jwks_uri=origin+'/keys',
                            id_token_signing_alg_values_supported=['RS256'],
                            subject_types_supported=['public'], response_types_supported=['code']))
        elif self.path == '/keys':
            key = self.server.key.public_key().public_numbers()
            jwk = dict(kty='RSA', kid='fixture', use='sig', alg='RS256',
                       n=b64(key.n.to_bytes(256, 'big')), e='AQAB')
            jwk.update(self.server.key_metadata)
            self.reply(dict(keys=[jwk]))
        else:
            self.send_error(404)

    def do_POST(self):
        assert self.path == '/token'
        body = parse_qs(self.rfile.read(int(self.headers['content-length'])).decode())
        query = self.server.flow
        assert challenge(body['code_verifier'][0]) == query['code_challenge'][0]
        if self.server.metadata.get("token_endpoint_auth_methods_supported") == ["client_secret_post"]:
            assert "Authorization" not in self.headers
            assert body["client_id"] == ["synthetic"] and body["client_secret"] == [self.server.secret]
        else:
            credentials = base64.b64encode(("synthetic:"+self.server.secret).encode()).decode()
            assert self.headers["Authorization"] == "Basic "+credentials
            assert "client_secret" not in body
        assert body['redirect_uri'] == query['redirect_uri']
        claims = dict(iss=self.server.issuer, aud='synthetic', sub='member-a', iat=int(time.time()),
                      exp=int(time.time())+60, nonce=query['nonce'][0])
        if body['code'] == ['ambiguous']:
            claims['groups'] = ['maps', 'stories']
        else:
            claims['groups'] = ['maps', 'unrelated']
        variant = body['code'][0]
        changes = {
            'wrong-nonce': dict(nonce='different'),
            'wrong-issuer': dict(iss='https://other.invalid'),
            'wrong-client': dict(aud='other'),
            'extra-client': dict(aud=['synthetic', 'other'], azp='synthetic'),
            'wrong-party': dict(azp='other'),
            'expired': dict(exp=int(time.time())-1),
            'future': dict(nbf=int(time.time())+120),
            'array': dict(aud=['synthetic'], azp='synthetic'),
        }
        claims.update(changes.get(variant, {}))
        header = dict(alg='RS256', kid='another' if variant == 'wrong-key' else 'fixture')
        if variant == 'access-token':
            header['typ'] = 'at+jwt'
        elif variant == 'array':
            header['typ'] = 'JWT'
        signing = '.'.join(b64(json.dumps(x).encode()) for x in (header, claims))
        signature = self.server.key.sign(signing.encode(), padding.PKCS1v15(), hashes.SHA256())
        if variant == 'invalid-signature':
            signature = bytes(len(signature))
        self.reply(dict(access_token='fixture', token_type='Bearer', id_token=signing+'.'+b64(signature)))


def check(base, password, issuer, roles):
    prefix = urlparse(base).path
    def request(path, body=None, *, token=None, cookie=None, expect=200, method=None, denied=None):
        headers = {'Content-Type': 'application/json'}
        if token:
            headers['Authorization'] = 'Bearer '+token
        if cookie:
            headers['Cookie'] = cookie
        conn = http.client.HTTPConnection(urlparse(base).netloc, timeout=20)
        conn.request(method or ('POST' if body is not None else 'GET'), prefix+'/api/v1'+path,
                     None if body is None else json.dumps(body), headers)
        response = conn.getresponse()
        data = response.read()
        conn.close()
        assert response.status == expect, (path.split('?')[0], response.status, expect)
        assert response.getheader('PWQ-Sync-Denied') == denied
        if expect == 303:
            return response.getheader('Location'), response.getheader('Set-Cookie')
        if not data or expect >= 400:
            return None
        if response.getheader('Content-Type','').startswith('text/html'):
            return data.decode()
        result = json.loads(data)
        if 'url' in result:
            return result['url'], response.getheader('Set-Cookie')
        return result

    credentials = dict(username='admin', password=password)
    web = request('/login', credentials)['token']
    request('/native/password', dict(username='admin', password='bad', platform='android'), expect=401)
    phone = request('/native/password', dict(credentials, platform='android'))
    desktop = request('/native/password', dict(credentials, platform='desktop'))
    assert request('/workspaces', token=desktop['token']) == request('/workspaces', token=web)
    request('/devices', token=desktop['token'], expect=403)
    request('/logout', {}, token=desktop['token'], expect=204)
    request('/workspaces', token=desktop['token'], expect=401)
    verifier = secrets.token_urlsafe(32)
    qr = request('/native/qr', dict(challenge=challenge(verifier)))
    exchange = dict(method='qr', id=qr['id'], verifier=verifier)
    assert request('/native/exchange', exchange)['pending']
    request('/native/approve', qr, token=phone['token'], expect=204)
    request('/native/approve', qr, token=phone['token'], expect=403)
    request('/native/exchange', dict(exchange, verifier='wrong'), expect=401)
    delegated = request('/native/exchange', exchange)
    request('/native/exchange', exchange, expect=401)
    assert request('/workspaces', token=delegated['token'])
    # Use the same owner's campaign and the same access rules for all sign-in flows.
    workspace = next(w['id'] for w in request('/workspaces', token=web) if w['role'] == 'owner')
    campaigns = '/workspaces/' + workspace + '/campaigns'
    campaign = request(campaigns, dict(name='Harbour'), token=web)
    sync = campaigns + '/' + campaign['id'] + '/sync'
    pins = sync + '/pins'

    def check_sync(token, allowed):
        inventory = request(sync, token=token)
        assert inventory['metadata_allowed'] is allowed
        version = int(inventory['resources'].get('pins', 0))
        change = dict(account=phone['user_id'], operation=media.uid(), base=version,
                      body=dict(order=[dict(id=media.uid(), active=True)]))
        if allowed:
            result = request(pins, change, token=token, method='PUT')
            assert result['version'] == version + 1
            assert request(pins, token=token)['body'] == change['body']
            assert request(sync, token=token)['resources']['pins'] == str(version + 1)
        else:
            assert 'pins' not in inventory['resources']
            request(pins, token=token, expect=403, denied='credential')
            request(pins, change, token=token, method='PUT', expect=403, denied='credential')

    check_sync(delegated['token'], True)
    # A real permission denial must not ask a signed-in viewer to reauthenticate.
    shared = roles[0] + '/campaigns'
    other_campaign = request(shared, dict(name='View only'), token=roles[1])
    request(shared + '/' + other_campaign['id'] + '/sync/roster',
            token=delegated['token'], expect=403)
    # User-defined labels cannot confer native privileges, even via QR delegation.
    manual = request('/devices', dict(label='PWQ Android'), token=web)
    check_sync(manual['token'], False)
    limited = request('/native/qr', dict(challenge=challenge(verifier)))
    request('/native/approve', limited, token=manual['token'], expect=204)
    child = request('/native/exchange', dict(exchange, id=limited['id']))
    check_sync(child['token'], False)

    devices = {d['id']: d for d in request('/devices', token=web)}
    for credential, delegated_login in [(phone, False), (delegated, True)]:
        details = request('/account', token=credential['token'])
        assert details['session'] == {
            'reference': credential['id'][:8], 'delegated': delegated_login,
            'expires': devices[credential['id']]['expires']
        }
        assert set(details) == {'user_id', 'username', 'session'}
        request('/devices', token=credential['token'], expect=403)
    assert devices[delegated['id']]['approved_by'] == phone['id']
    assert devices[delegated['id']]['kind'] == 'qr' and devices[phone['id']]['kind'] == 'device'
    assert all('created' in d and 'token' not in d for d in devices.values())
    other = request('/native/qr', dict(challenge=challenge(secrets.token_urlsafe(32))))
    request('/native/approve', other, token=delegated['token'], expect=403)
    request('/browser/qr',dict(challenge=challenge(verifier),origin='https://pwq.invalid/path'),expect=400)
    browser_qr = request('/browser/qr',dict(challenge=challenge(verifier),origin='https://pwq.invalid'))
    assert len(browser_qr['pixels'])==browser_qr['width']**2
    proof=dict(exchange,id=browser_qr['id'])
    request('/native/exchange', proof, expect=401)
    assert request('/browser/exchange',proof)['pending']
    request('/native/approve',dict(id=browser_qr['id']),token=phone['token'],expect=204)
    browser=request('/browser/exchange',proof)['token']
    request('/browser/exchange',proof,expect=401)
    request('/devices',token=browser,expect=403)
    check_sync(browser, False)
    request('/join/preview',dict(invitation='invalid'),token=browser,expect=404)
    request('/join/preview',dict(invitation='invalid'),token=delegated['token'],expect=403)
    request('/devices/'+phone['id'], token=web, method='DELETE', expect=204)
    request('/account',token=browser,expect=401)
    request('/workspaces', token=delegated['token'], expect=401)
    request('/account', token=delegated['token'], expect=401)
    request(pins, token=delegated['token'], expect=401)

    enabled = request('/oauth/providers', token=web)
    assert enabled == {'enabled': ['discord','google','facebook','oidc'], 'linked': []}
    request('/oauth/link/oidc', {}, token=delegated['token'], expect=401)
    request('/oauth/link/unknown', {}, token=web, expect=404)
    params = dict(state=secrets.token_urlsafe(32), challenge=challenge(verifier),
                  port=51307, platform='desktop')
    menu = request('/oauth/choose?'+urlencode(params))
    for label in ('Discord', 'Google', 'Facebook', 'Single sign-on'):
        assert 'Continue with '+label in menu
    wizard_menu=request('/oauth/choose?'+urlencode(dict(params,wizard='true')))
    assert 'wizard=true' in wizard_menu and 'wizard=true' not in menu
    assert 'GitHub' not in menu
    assert f"href='{prefix}/api/v1/oauth/start/discord?" in menu
    request('/oauth/choose?'+urlencode(dict(params,port=80)),expect=400)
    # Validate social redirects locally, without contacting the providers.
    for provider, domain in [('discord','discord.com'), ('facebook','www.facebook.com')]:
        url, cookie = request('/oauth/start/'+provider+'?'+urlencode(params), expect=303)
        assert urlparse(url).hostname == domain
        fields = parse_qs(urlparse(url).query)
        assert fields['redirect_uri']==['https://pwq.invalid'+prefix+'/api/v1/oauth/callback/'+provider]
        assert 'client_secret' not in fields
        assert fields['state'][0] != params['state']
        assert 'HttpOnly' in cookie
    def start(link=False, wizard=False):
        params = dict(state=secrets.token_urlsafe(32), challenge=challenge(verifier),
                      port=51307, platform='desktop')
        if wizard:
            params['wizard'] = 'true'
        if link:
            url, cookie = request('/oauth/link/oidc', {}, token=web)
        else:
            url, cookie = request('/oauth/start/oidc?'+urlencode(params), expect=303)
        assert 'HttpOnly' in cookie and 'Secure' in cookie
        issuer.flow = parse_qs(urlparse(url).query)
        assert issuer.flow['code_challenge_method'] == ['S256']
        callback = '/oauth/callback/oidc?state='+issuer.flow['state'][0]+'&code='
        return callback, cookie.split(';')[0], params

    callback, cookie, _ = start(True)
    request(callback+'test', expect=403)
    assert 'Account linked' in request(callback+'test', cookie=cookie)
    request(callback+'test', cookie=cookie, expect=403)
    assert request('/oauth/providers', token=web)['linked'] == ['oidc']
    assert request('/browser/providers')==dict(enabled=enabled['enabled'])
    url,cookie=request('/browser/oauth/oidc',dict(challenge=challenge(verifier)))
    issuer.flow=parse_qs(urlparse(url).query)
    callback='/oauth/callback/oidc?state='+issuer.flow['state'][0]+'&code=ambiguous'
    dest,_=request(callback,cookie=cookie.split(';')[0],expect=303)
    assert dest.startswith(prefix+'/#signin=') and len(dest)==len(prefix)+73
    proof=dict(method='oauth',code=dest.split('=')[1],verifier=verifier)
    request('/native/exchange',proof,expect=401)
    request('/browser/exchange',dict(proof,verifier='wrong'),expect=401)
    browser=request('/browser/exchange',proof)['token']
    request('/browser/exchange',proof,expect=401)
    assert request('/oauth/providers',token=browser)['linked']==['oidc']
    check_sync(browser, True)
    request('/logout',{},token=browser,expect=204)
    for variant in ('wrong-nonce', 'wrong-issuer', 'wrong-client', 'extra-client',
                    'wrong-party', 'expired', 'future', 'wrong-key', 'invalid-signature', 'access-token'):
        callback, cookie, _ = start()
        request(callback+variant, cookie=cookie, expect=401)
    for override in (dict(use='enc'), dict(alg='RS512'), dict(key_ops=['encrypt'])):
        issuer.key_metadata = override
        callback, cookie, _ = start()
        request(callback+'test', cookie=cookie, expect=401)
    issuer.key_metadata = {}
    ws, owner, subject = roles
    suggestions = ws + '/role-hints'
    assert request(suggestions, token=owner) == []
    request(suggestions, token=web, expect=403)
    callback, cookie, _ = start()
    request(callback+'ambiguous', cookie=cookie, expect=303)
    assert request(suggestions, token=owner) == []
    callback, cookie, params = start()
    url, _ = request(callback+'test', cookie=cookie, expect=303)
    assert url.startswith('http://127.0.0.1:51307/pwq/callback?state='+params['state']+'&code=')
    code = parse_qs(urlparse(url).query)['code'][0]
    redeem = dict(method='oauth', code=code, verifier=verifier)
    request('/native/exchange', dict(redeem,verifier='wrong'), expect=401)
    signed = request('/native/exchange', redeem)
    request('/native/exchange', redeem, expect=401)
    assert signed['user_id'] == phone['user_id']
    request('/devices', token=signed['token'], expect=403)
    check_sync(signed['token'], True)
    callback, cookie, _ = start(wizard=True)
    url, _ = request(callback+'test', cookie=cookie, expect=303)
    proof = dict(code=parse_qs(urlparse(url).query)['code'][0], verifier=verifier)
    request('/native/exchange', dict(proof,method='oauth'), expect=401)
    lease = request('/native/wizard/exchange', proof, token=signed['token'])
    request('/native/wizard/exchange', proof, token=signed['token'], expect=401)
    request('/account', token=lease['token'], expect=401)
    request('/native/wizard', token=lease['token'], method='DELETE', expect=204)
    proposal, = request(suggestions, token=owner)
    assert proposal['role'] == 'editor' and proposal['user_id'] == subject
    assert set(proposal) == {'id','role','user_id'}
    assert request(ws+'/catalog', token=web)['role'] == 'viewer'
    callback, cookie, _ = start()
    request(callback+'test', cookie=cookie, expect=303)
    payload = dict(expected_role='viewer', role='editor', suggestion=proposal['id'])
    change = ws+'/members/'+subject
    request(change, payload, token=owner, method='PATCH', expect=409)
    payload['suggestion'] = request(suggestions, token=owner)[0]['id']
    request(change, dict(payload,role='player'), token=owner, method='PATCH', expect=409)
    request(change, payload, token=owner, method='PATCH', expect=204)
    assert request(ws+'/catalog', token=web)['role'] == 'editor'
    assert request(suggestions, token=owner) == []
    request(change, dict(expected_role='editor',role='viewer'), token=owner, method='PATCH', expect=204)
    callback, cookie, params = start()
    # The signing key can rotate while the browser is at the provider.
    issuer.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    issuer.metadata = dict(token_endpoint_auth_methods_supported=['client_secret_post'])
    url, _ = request(callback+'array', cookie=cookie, expect=303)
    pending = dict(redeem,code=parse_qs(urlparse(url).query)['code'][0])
    assert len(request(suggestions, token=owner)) == 1
    request('/account/logout-others', dict(current=password), token=web, expect=204)
    request('/native/exchange', pending, expect=401)
    request('/account', token=signed['token'], expect=401)
    request(sync, token=signed['token'], expect=401)
    assert request('/oauth/providers', token=web)['linked'] == ['oidc']
    callback, cookie, _ = start()
    url, _ = request(callback+'test', cookie=cookie, expect=303)
    pending = dict(redeem,code=parse_qs(urlparse(url).query)['code'][0])
    request('/oauth/link/oidc', method='DELETE', token=web, expect=204)
    assert request(suggestions, token=owner) == []
    request('/native/exchange', pending, expect=401)
    assert not request('/oauth/providers', token=web)['linked']
    actions = {e["action"] for e in request('/account/activity', token=web)}
    assert {'App password sign-in','Signed out','Browser sign-in','QR sign-in','Approved QR sign-in',
            'Signed out other devices','Revoked device','Provider sign-in','Linked provider','Unlinked provider'} <= actions
    print('Passed native login, QR consent, delegated revocation and OIDC with a synthetic issuer')


def enable_test_tls(tmp, server):
    """Use an ephemeral CA trusted only by this fixture’s client."""
    tls = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    subject = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, 'PWQ test')])
    now = datetime.datetime.now(datetime.timezone.utc)
    def cert(key):
        return (x509.CertificateBuilder().issuer_name(subject).public_key(key.public_key())
                .serial_number(x509.random_serial_number()).not_valid_before(now-datetime.timedelta(minutes=1))
                .not_valid_after(now+datetime.timedelta(hours=1)))
    root = cert(tls).subject_name(subject).add_extension(x509.BasicConstraints(ca=True, path_length=0), True).sign(tls, hashes.SHA256())
    pem = serialization.Encoding.PEM
    ca = Path(tmp)/'ca.pem'
    ca.write_bytes(root.public_bytes(pem))
    leaf = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(x509.NameOID.COMMON_NAME, 'localhost')])
    san = x509.SubjectAlternativeName([x509.IPAddress(ipaddress.ip_address('127.0.0.1'))])
    signed = cert(leaf).subject_name(name).add_extension(san, False).sign(tls, hashes.SHA256())
    bundle = Path(tmp)/'test.pem'
    bundle.write_bytes(signed.public_bytes(pem)+leaf.private_bytes(pem, serialization.PrivateFormat.PKCS8, serialization.NoEncryption()))
    ssl_context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ssl_context.load_cert_chain(bundle)
    server.socket = ssl_context.wrap_socket(server.socket, server_side=True)
    return ca


def run(prefix=''):
    with tempfile.TemporaryDirectory() as tmp, HTTPServer(('127.0.0.1',0),Identity) as server:
        ca = enable_test_tls(tmp, server)
        server.issuer = 'https://127.0.0.1:'+str(server.server_port)
        server.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        server.metadata = {}
        server.key_metadata = {}
        threading.Thread(target=server.serve_forever, daemon=True).start()
        config = {'SSL_CERT_FILE':str(ca), 'PWQ_PUBLIC_ORIGIN':'https://pwq.invalid', 'PWQ_OIDC_ISSUER':server.issuer}
        for key in ('GOOGLE','DISCORD','FACEBOOK','OIDC'):
            config['PWQ_'+key+'_CLIENT_ID'] = 'synthetic'
            config['PWQ_'+key+'_CLIENT_SECRET'] = secrets.token_hex(24)
        server.secret = config['PWQ_OIDC_CLIENT_SECRET']
        try:
            with media.database() as env:
                password = env['PWQ_ADMIN_PASSWORD']
                with media.server(env) as base:
                    admin = api(base, '/login', body=dict(username='admin', password=password))
                    original = '/workspaces/'+api(base, '/workspaces', admin['token'])[0]['id']
                    invite = api(base, original+'/invitations', admin['token'], {'role':'viewer'})
                    owner = api(base, '/register', body=dict(invite, username='robin', password=password))['token']
                    wid = api(base, '/workspaces', owner, {'name':'Test'})['id']
                    ws = '/workspaces/'+wid
                    invitation = api(base, ws+'/invitations', owner, {'role':'viewer'})
                    api(base, '/join', admin['token'], invitation)
                env.update(config, PWQ_BASE_PATH=prefix)
                env['PWQ_OIDC_ROLE_HINTS'] = json.dumps({wid:{'maps':'editor','stories':'player'}})
                with media.server(env) as base:
                    check(base+prefix, password, server, (ws,owner,admin['user_id']))
        finally:
            server.shutdown()


if __name__ == '__main__':
    run()
    run('/games/pwq')
