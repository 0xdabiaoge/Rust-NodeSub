#!/bin/sh
set -eu
[ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || exit 1
[ ! -e /opt/nodesub-panel ] || exit 1
tmp=$(mktemp -d)
cert=$tmp/panel.crt
key=$tmp/panel.key
openssl req -newkey rsa:2048 -x509 -nodes -days 1 -subj /CN=ci.example.org \
 -addext 'subjectAltName=DNS:ci.example.org,IP:127.0.0.1' -keyout "$key" -out "$cert"
panel(){
 sudo env SSL_CERT_FILE="$cert" CURL_CA_BUNDLE="$cert" sh install.sh --action "$1"
}
initial=nodesub:ci
if [ -d bundles ];then initial=nodesub:base;fi
printf '1\n%s\n2\n127.0.0.1\n19443\n2\n%s\n%s\ny\n' "$initial" "$cert" "$key" | panel 3
curl --cacert "$cert" -fsS https://127.0.0.1:19443/health | grep -qx ok
sudo test -S /opt/nodesub-panel/control/manager.sock
# Exercise renewal on a private copy with a local CA fixture, never contacting a CA.
mkdir -p "$tmp/deploy"
cp install.sh "$tmp/"
cp deploy/panel-acme.sh deploy/runtime.sh deploy/manager-service.sh "$tmp/deploy/"
printf '\nbot(){ [ "$1" = renew ]; }\n' >>"$tmp/deploy/panel-acme.sh"
lineage=$(printf 127.0.0.1 | sha256sum | cut -c1-32)
live=/opt/nodesub-panel/acme/live/$lineage
sudo mkdir -p "$live"
printf '%s\n' "$lineage" | sudo tee /opt/nodesub-panel/tls/auto >/dev/null
openssl req -newkey rsa:2048 -x509 -nodes -days 2 -subj /CN=ci.example.org \
 -addext 'subjectAltName=DNS:ci.example.org,IP:127.0.0.1' -keyout "$tmp/new.key" -out "$tmp/new.crt"
sudo cp "$tmp/new.crt" "$live/fullchain.pem"
sudo cp "$key" "$live/privkey.pem"
renew(){
 sudo env SSL_CERT_FILE="$tmp/new.crt" CURL_CA_BUNDLE="$tmp/new.crt" sh "$tmp/install.sh" --action renew
}
if renew;then exit 1;fi
sudo cmp "$cert" /opt/nodesub-panel/tls/fullchain.pem
sudo cp "$tmp/new.key" "$live/privkey.pem"
renew
renew
curl --cacert "$tmp/new.crt" -fsS https://127.0.0.1:19443/health | grep -qx ok
printf '1\nci.example.org\n19444\n2\n%s\n%s\ny\n' "$cert" "$key" | panel 4
curl --cacert "$cert" --resolve ci.example.org:19444:127.0.0.1 -fsS https://ci.example.org:19444/health | grep -qx ok
printf '3\nci.example.org\n443\ny\n' | panel 4
curl -fsS http://127.0.0.1:18080/health | grep -qx ok
sudo python3 - <<'PY'
import json, socket, time, urllib.request
from pathlib import Path
admin=next(x.split('=',1)[1] for x in Path('/opt/nodesub-panel/.env').read_text().splitlines() if x.startswith('ADMIN_TOKEN='))
base='http://127.0.0.1:18080/api/maintenance'
def api(body=None,operation='sync'):
    headers={'Authorization':'Bearer '+admin,'X-NodeSub-Operation':operation,'Content-Type':'application/json'}
    request=urllib.request.Request(base,body,headers)
    with urllib.request.urlopen(request,timeout=20) as res: return json.load(res)
def request(**obj):
    with socket.socket(socket.AF_UNIX) as s:
        s.connect('/opt/nodesub-panel/control/manager.sock')
        s.sendall(json.dumps(obj).encode()+b'\n')
        return json.loads(s.makefile().readline())
status=api()
assert status['nonce']==request(op='status')['nonce']
assert 'error' in request(op='sync',nonce='invalid')
assert 'error' in request(op='upgrade',target='invalid',nonce=status['nonce'])
operation='local' if Path('bundles').is_dir() else 'sync'
target=status['local']['id'] if operation=='local' else ''
assert api(json.dumps(dict(op=operation,nonce=status['nonce'],target=target)).encode(),operation)['queued']
for _ in range(150):
    time.sleep(1)
    status=request(op='status')
    if not status['busy']: break
assert status['history'][0]['state']=='完成'
if operation=='local':
    assert api()['current']['id']==target
PY
sudo test ! -e /opt/nodesub-panel/.previous
sudo test ! -e /opt/nodesub-panel/.old-image
if docker image inspect rust-nodesub:managed-previous >/dev/null 2>&1;then exit 1;fi
if [ -d bundles ];then
 curl -fsS http://127.0.0.1:18080/artifact/agent-key.pem | openssl pkey -pubin -noout
 curl -fsS http://127.0.0.1:18080/artifact/agent-amd64 | cmp - bundles/agent-amd64
 sudo python3 - <<'PY'
from pathlib import Path
import json,subprocess,tempfile,hashlib
root=Path('/opt/nodesub-panel/artifacts')
for arch in ('amd64','arm64'):
    u=json.loads((root/f'update-{arch}.json').read_bytes())
    assert u['arch']==arch
    assert u['sha256']==hashlib.sha256((root/f'agent-{arch}').read_bytes()).hexdigest()
    raw=f"nodesub-agent-v1 {arch} {u['serial']} {u['sha256']}".encode()
    with tempfile.NamedTemporaryFile() as sig:
        sig.write(bytes(u['signature']))
        sig.flush()
        cmd=['openssl','dgst','-sha256','-verify',root/'agent-key.pem','-signature',sig.name]
        subprocess.run(cmd,input=raw,check=True)
        assert subprocess.run(cmd,input=raw+b'x',capture_output=True).returncode!=0
PY
fi
if printf 'cancel\n' | panel 12;then exit 1;fi
sudo test -s /opt/nodesub-panel/.env
printf 'DELETE nodesub_panel\n' | panel 12
sudo test ! -e /opt/nodesub-panel
docker image inspect nodesub:ci >/dev/null
if docker volume inspect nodesub_panel_state >/dev/null 2>&1;then exit 1;fi
rm -f "$cert" "$key"
rm -f "$tmp/deploy/runtime.sh" "$tmp/deploy/manager-service.sh" "$tmp/new.key" "$tmp/new.crt" "$tmp/install.sh" "$tmp/deploy/panel-acme.sh"
rmdir "$tmp/deploy" "$tmp"
