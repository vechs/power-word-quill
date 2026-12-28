"""Verify discovery is private, live and independent of external billing."""
import subprocess
import urllib.request
from accounts import api
from media import database, server

with database() as env:
    def sql(cmd):
        subprocess.run(["psql", env["PWQ_DATABASE_URL"], "-Xq", "-v", "ON_ERROR_STOP=1", "-c", cmd], check=True)
    with server(env) as base:
        login = api(base, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))
        key = login["token"]
        path = "/capabilities"
        api(base, path, status=401)
        device = api(base, "/devices", key, dict(label="Example"))["token"]
        api(base, path, device, status=403)
        with urllib.request.urlopen(urllib.request.Request(base+"/api/v1"+path, headers={
                "Authorization":"Bearer "+key})) as r:
            assert "no-store" in r.headers["Cache-Control"]
        original = api(base, path, key)
        assert original["version"] == 1 and original["deployment"] == "self_hosted"
        assert original["tier"] is None and original["billing"]["plans"] == []
        assert not original["capabilities"]["billing"]
        assert original["capabilities"]["campaign_wizard"]
        assert original["campaigns"]["limit"] is None and original["storage"]["limit_bytes"] is None
        wid = api(base,"/workspaces",key)[0]["id"]
        api(base,"/workspaces/"+wid+"/campaigns",key,dict(name="Glass Harbour"))
        sql(f"INSERT INTO intelligence_plans VALUES ('{login['user_id']}',2000,now()+interval '1 hour','test')")
        updated = api(base,path,key)
        assert updated["campaigns"]["owned"] == original["campaigns"]["owned"] + 1
        assert updated["intelligence"]["monthly_bytes"] == 2000
        assert updated["capabilities"]["managed_intelligence"]
        sql("UPDATE intelligence_plans SET valid_until=now()")
        assert not api(base,path,key)["capabilities"]["managed_intelligence"]
        api(base,"/logout",key,{},status=204)
        api(base,path,key,status=401)
    sql("CREATE OR REPLACE FUNCTION public.pwq_entitlement_version() RETURNS integer LANGUAGE sql AS 'SELECT 99'")
    run = subprocess.run(["quill_server"], env=env, capture_output=True,timeout=8)
    assert run.returncode and b"Entitlement contract" in run.stderr
print("Capability discovery, ownership, expiry, logout and incompatible provider checks passed")
