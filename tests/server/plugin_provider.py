"""Non-commercial provider contract and scope regression with synthetic data only."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import subprocess
import tempfile
import threading
import time
import urllib.request

from accounts import api
from media import database, server, uid

outgoing = secrets.token_hex(24)
callback = secrets.token_hex(24)
requests = []
offer = dict(tier="Annual", storage_gb=2, campaigns=5, monthly_bytes=500, monthly_usd_micros=5,
             relay=True, mcp=False, api=False, wizard=True, checkout=True, price_id="synthetic-internal")
billing = dict(portal=True, plans=[offer], customer="synthetic-customer")
redirect = "https://billing.stripe.com.example.invalid/"
retire_during_checkout = False


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, value):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(value).encode())

    def do_GET(self):
        assert self.path == "/v1/health"
        assert self.headers["Authorization"] == "Bearer "+outgoing
        self.respond({"api": 1, "status": "ok"})

    def do_POST(self):
        assert self.headers["Authorization"] == "Bearer "+outgoing
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert set(body) == {"account"}
        requests.append((self.path, body["account"]))
        if self.path == "/v1/policy":
            self.respond(dict(version=1,revision=time.time_ns(),valid_until="2099-01-01T00:00:00Z",
                tier="Synthetic",rates=[],billing=billing,allowances={"storage.bytes": 9000, "campaigns.owned": 1,
                "api.calls_per_minute": 42, "models.monthly_bytes": 0, "models.monthly_usd_micros": 0},
                capabilities={"developer.api": False, "hosted.mcp": False, "managed.relay": True}))
        elif self.path == "/v1/checkout/Annual":
            if retire_during_checkout:
                sql("UPDATE pwq_plugins.installed SET version='2.0.0' WHERE id='sample'")
            self.respond({"url":"https://checkout.stripe.com/c/pay/fixture"})
        elif self.path == "/v1/portal":
            self.respond({"url":redirect})
        else:
            self.send_error(404)


with tempfile.TemporaryDirectory() as temp, database() as env:
    root = Path(temp)
    def sql(statement):
        return subprocess.check_output(["psql","-XqAt","-v","ON_ERROR_STOP=1",env["PWQ_DATABASE_URL"],
                                        "-c",statement], text=True).strip()

    with server(env) as base:
        login = api(base,"/login",body=dict(username="admin",password=env["PWQ_ADMIN_PASSWORD"]))
        token, account = login["token"], login["user_id"]
        wid = api(base,"/workspaces",token)[0]["id"]
        device = api(base,"/devices",token,dict(label="Fixture"))["token"]
    sql("SELECT pwq_enable_policy()")
    registry=root/"plugins.yaml"
    (root/"plugin.yaml").write_text("""
apiVersion: plugins.pwq.app/v1
kind: Plugin
metadata: {id: sample, name: Example, version: 1.1.0, publisher: PWQ}
runtime: {type: service}
provides: [entitlements, billing]
permissions: [accounts.identity.read, relays.verify]
ui:
  pages:
    - id: plan
      component: dashboard
      location: account
      title: Plan and usage
      tab: Plan
      icon: credit-card
      sections:
        - {component: summary-card, source: account.subscription}
        - {component: usage-meter, source: account.storage, format: bytes}
        - {component: usage-meter, source: account.campaigns, format: count}
        - {component: usage-meter, source: account.intelligence, format: bytes}
        - {component: usage-meter, source: account.budget, format: currency}
        - {component: comparison-table, source: catalogue.plans}
        - {component: action, action: billing.compare, icon: credit-card}
        - {component: action, action: billing.manage, icon: receipt}
""")
    (root/"out").write_text(outgoing)
    (root/"callback").write_text(callback)
    with ThreadingHTTPServer(("127.0.0.1",0),Provider) as provider:
        threading.Thread(target=provider.serve_forever,daemon=True).start()
        env["PWQ_PLUGIN_REGISTRY"]=str(registry)
        registry.write_text(f"""
directory: {root}
providers: {{entitlements: sample, billing: sample}}
installed:
  - id: sample
    enabled: true
    required: true
    grants: [accounts.identity.read, relays.verify]
    manifest: plugin.yaml
    service:
      endpoint: http://127.0.0.1:{provider.server_port}
      credentials_file: {root}/out
      verification_file: {root}/callback
""")
        with server(env) as base:
            data = api(base,"/capabilities",token)
            profile = api(base,"/account/settings",token)
            assert data["tier"] == "Synthetic" and data["capabilities"]["billing"]
            assert "synthetic-internal" not in json.dumps(data)
            assert "synthetic-customer" not in json.dumps(data)
            assert data["billing"]["portal"] and data["billing"]["plans"][0]["tier"] == "Annual"
            assert data["plugins"] == profile["plugins"] and profile["managed_billing"]
            dashboard = profile["plugins"][0]["pages"][0]
            assert dashboard["tab"] == "Plan" and len(dashboard["sections"]) == 8
            assert account not in json.dumps(dashboard)
            assert "plugins" not in api(base,"/account/settings",device)
            campaigns="/workspaces/"+wid+"/campaigns"
            api(base,campaigns,token,dict(name="Only campaign"))
            api(base,campaigns,token,dict(name="One too many"),status=409)
            cid=sql("SELECT id FROM campaigns")
            sql(f"""INSERT INTO campaign_relays(workspace_id,campaign_id,revision,relay_url,world,shared,foundry_origin,payer)
                VALUES ('{wid}','{cid}',3,'https://test.invalid','example',true,'https://world.invalid','{account}')""")
            check=dict(workspace=wid,campaign=cid,payer=account,revision=3,relay_url="https://test.invalid",
                       world="example",shared=True,foundry_origin="https://world.invalid")
            checks=dict(checks=[check,dict(check,revision=4),dict(check,shared=False),dict(check,payer=uid())])
            path="/plugins/sample/relay-grants"
            for credential in (token, outgoing, device):
                api(base,path,credential,checks,status=403)
            assert api(base,path,callback,checks)=={"active":[True,False,False,False]}
            sql("UPDATE campaign_relays SET revision=5")
            assert not any(api(base,path,callback,checks)["active"])

            def pay(path, credential, expected):
                req=urllib.request.Request(base+"/cloud/"+path, data=None if path=="account" else b"", headers={"Authorization":"Bearer "+credential})
                try:
                    response=urllib.request.urlopen(req,timeout=5)
                except urllib.error.HTTPError as e:
                    response=e
                with response:
                    assert response.status==expected,(path,response.status)
                    if path=="account" and expected==200:
                        assert "no-store" in response.headers["Cache-Control"]
                        result=json.load(response)
                        assert result["tier"]=="Synthetic" and result["owned"]==1
                        assert result["calls_per_minute"]==42 and result["storage_remaining_bytes"]==9000-result["storage_used"]
                        assert account not in json.dumps(result)
                    elif expected==200:
                        assert "no-store" in response.headers["Cache-Control"]
                        assert json.load(response)["url"] == (redirect if path == "portal" else "https://checkout.stripe.com/c/pay/fixture")
            pay("account",device,403)
            pay("account",token,200)
            pay("checkout/Annual",device,403)
            sql("UPDATE devices SET browser_qr=true WHERE is_login")
            qr = api(base,"/capabilities",token)
            assert not qr["billing"]["portal"] and not qr["billing"]["plans"][0]["checkout"]
            pay("checkout/Annual",token,403)
            pay("portal",token,403)
            sql("UPDATE devices SET browser_qr=false WHERE is_login")
            pay("checkout/Annual",token,200)
            pay("checkout/Unknown",token,403)
            offer["checkout"] = False
            pay("checkout/Annual",token,403)
            offer["checkout"] = True
            billing["plans"] = [offer, offer]
            pay("checkout/Annual",token,403)
            billing["plans"] = [offer]
            billing["portal"] = False
            pay("portal",token,403)
            billing["portal"] = True
            pay("portal",token,503)
            redirect = "https://billing.stripe.com/p/session/fixture"
            pay("portal",token,200)
            retire_during_checkout = True
            pay("checkout/Annual",token,503)
            pay("checkout/Annual",token,503)
            assert api(base,"/account/settings",token)["plugins"] == []
            assert [r for r in requests if "portal" in r[0]] == [("/v1/portal",account)] * 2
            assert [r for r in requests if "checkout" in r[0]] == [("/v1/checkout/Annual",account)] * 2
        # A dashboard may omit individual payment actions. A stale client
        # cannot invoke routes which no longer have a declared binding.
        manifest = root/"plugin.yaml"
        manifest.write_text(manifest.read_text().split("        - {component: comparison-table")[0])
        with server(env) as base:
            data = api(base,"/capabilities",token)
            assert data["capabilities"]["billing"] and data["plugins"]
            assert not data["billing"]["portal"] and data["billing"]["plans"] == []
            pay("checkout/Annual",token,403)
            pay("portal",token,403)
            assert len([r for r in requests if r[0] != "/v1/policy"]) == 4
        # Policy providers without payment routes must not advertise checkout.
        manifest.write_text(manifest.read_text().split("ui:")[0].replace("entitlements, billing", "entitlements"))
        registry.write_text(registry.read_text().replace(", billing: sample", ""))
        with server(env) as base:
            data = api(base,"/capabilities",token)
            assert not data["capabilities"]["billing"] and data["plugins"] == []
            assert api(base,"/account/settings",token)["plugins"] == []
            assert "managed_billing" not in api(base,"/account/settings",token)
            pay("checkout/Annual",token,404)
        provider.shutdown()
print("Provider billing identity, capacity, outbound redirect and scoped relay decisions passed")
