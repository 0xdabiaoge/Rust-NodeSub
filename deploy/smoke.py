"""CI only. Exercises a disposable controller without opening an Agent port."""
import json
import os
import secrets
import uuid
import hashlib
from websockets.sync.client import connect
import time
import urllib.request
import urllib.error
from urllib.parse import urlsplit

assert os.environ.get("GITHUB_ACTIONS") == "true"
origin = "http://127.0.0.1:18080"
def api(path, payload=None, auth=True, status=200, extra=None):
    headers = {}
    if auth:
        headers["Authorization"] = "Bearer " + os.environ["ADMIN_TOKEN"]
    if isinstance(payload, dict):
        payload = json.dumps(payload).encode()
        headers["Content-Type"] = "application/json"
    headers.update(extra or {})
    req = urllib.request.Request(origin+path, payload, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=5) as resp:
            assert status == resp.status
            return json.load(resp) if resp.headers.get_content_type() == "application/json" else resp.read()
    except urllib.error.HTTPError as error:
        assert status == error.code, (status, error.code)
for i in range(30):
    try:
        if api("/health") == b"ok":
            break
    except urllib.error.URLError:
        time.sleep(1)
else:
    raise RuntimeError("controller unavailable")

def action(op, data, key="", **fields):
    return api("/api/action", dict(op=op, data=data, id=key, **fields))
api("/api/state", auth=False, status=401)
api("/api/maintenance",auth=False,status=401)
api("/api/maintenance",{},auth=False,status=401)
api("/api/maintenance",dict(op="unknown",target="",nonce="a"*48),status=400)
api("/api/state",extra={"Sec-Fetch-Site":"cross-site"},status=401)
machine=action("machine",dict(host="node.example.org",pool="20001-20002",stats=0,name="Fixture"))["id"]
ticket=action("ticket",{},machine)["ticket"]
agent_token=api("/enroll/"+machine,dict(ticket=ticket),False)["token"]
assert agent_token
api("/enroll/"+machine,dict(ticket=ticket),False,401)
member=action("member",dict(name="Alice"))["id"]
cert=action("selfCert",dict(server=machine,host="node.example.org"))["alias"]
listener=action("listener",dict(name="Demo",kind="vless",server=machine,port=0,listen="::",sni="node.example.org",cert=cert,tls="tls"),member=member)["id"]
state=api("/api/state")
assert state["listeners"][listener]["port"] in [20001,20002]
assert "PRIVATE KEY" not in json.dumps(state)
password=secrets.token_hex(8)
source=action("source",dict(name="Origin",text=f"trojan://{password}@example.org:443#Paris"))["id"]
action("external",[source],member)
profile=action("profile",dict(name="Group",prefix="EU ",include="Paris",groups="West=Paris"))["id"]
share=action("share",dict(name="Test",member=member,profile=profile))["id"]
assert api("/api/preview/"+share)["after"] == 1
assert "url" not in api("/api/state")["ops"]["shares"][share]
link=urlsplit(api("/api/reveal/share/"+share,{})["value"]).path
assert api(link+"?target=mihomo",auth=False)["proxies"][0]["name"]=="EU Paris"
assert api(link+"?target=sing-box",auth=False)["outbounds"][0]["password"]==password
uid=next(iter(state["grants"]))
assert not state["grants"][uid]["confirmed"]
report=dict(ledger_id=str(uuid.uuid4()),status="CI")
with connect("ws://127.0.0.1:18080/ws/"+machine,
             additional_headers={"Authorization":agent_token},open_timeout=5) as ws:
    ws.send(json.dumps(report))
    frame=ws.recv(timeout=5)
    raw=frame.split('"plan":',1)[1]
    plan,end=json.JSONDecoder().raw_decode(raw)
    assert plan["entries"][0][1][0]["name"]==uid
    report["applied"]=hashlib.sha256(raw[:end].encode()).hexdigest()
    report["totals"]={uid+"/up":13,uid+"/down":29}
    for _ in range(2):
        time.sleep(0.65)
        ws.send(json.dumps(report))
        ws.recv(timeout=5)
    grant=api("/api/state")["grants"][uid]
    assert grant["confirmed"] and grant["up"]==13 and grant["down"]==29
    assert "key" not in grant and "uri" not in grant
    assert api("/api/reveal/grant/"+uid,{})["value"].startswith("vless://")
    action("renew",{},uid)
    assert not api("/api/state")["grants"][uid]["confirmed"]
backup=api("/api/backup")
assert backup.startswith(b"NSB1") and password.encode() not in backup
api("/api/restore",backup[:-1]+bytes([backup[-1]^1]),status=400)
info=api("/api/restore",backup)
assert info["servers"]==1
api("/api/restore",backup,extra={"x-confirm-restore":info["confirm"]})
assert api("/api/state")["machines"][machine]["blocked"]
print("Controller smoke checks passed")
