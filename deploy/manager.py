"""Local fixed-operation broker. No HTTP listener, no Docker API passthrough."""
import fcntl, hashlib, json, os, platform, re, secrets, shutil, socketserver, socket, struct
import subprocess, threading, time, urllib.request
from pathlib import Path

ROOT = Path('/opt/nodesub-panel')
SOCK = ROOT/'control'/'manager.sock'
STATE = ROOT/'.maintenance.json'
ARCH = {'x86_64':'amd64','aarch64':'arm64'}[platform.machine()]
VERSION = re.compile(r'v[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}')
REPO = re.compile(r'[a-z0-9][a-z0-9-]{0,38}/[a-z0-9][a-z0-9_.-]{0,99}')
OPS = ('check','upgrade','local','restart','renew','sync','core')
lock = threading.Lock()
nonce = secrets.token_hex(24)
history = json.loads(STATE.read_text()) if STATE.exists() else []
latest = ''
last_start = -10

def capture(*args):
    return subprocess.check_output(args,timeout=5,stderr=subprocess.DEVNULL,text=True).strip()

def repository():
    file=ROOT/'registry'
    value=file.read_text().strip() if file.exists() else ''
    return value if REPO.fullmatch(value) and not value.endswith(('/.','/..')) else ''

def describe(ref):
    try:
        item=json.loads(capture('docker','image','inspect','--format','{{json .}}',ref))
        labels=item['Config'].get('Labels') or {}
        if item['Architecture']!=ARCH or item['Os']!='linux': return {}
        return dict(id=item['Id'],version=labels.get('org.opencontainers.image.version',''),
                    repo=labels.get('org.nodesub.repository',''),bundle=labels.get('org.nodesub.agents')=='v1')
    except (OSError,ValueError,subprocess.SubprocessError,KeyError): return {}

def fetch_release(repo, name):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self,*args,**kw): return None
    url='https://api.github.com/repos/'+repo+'/releases/'+name
    with urllib.request.build_opener(NoRedirect).open(url,timeout=15) as res:
        doc=json.loads(res.read(512000))
    if doc.get('draft') is not False or doc.get('prerelease') is not False:
        raise ValueError()
    tag=doc['tag_name']
    if not VERSION.fullmatch(tag): raise ValueError()
    return tag,doc.get("body") or ""

def containers():
    result=[]
    try:
        lines=capture('docker','ps','-a','--filter','label=com.docker.compose.project=nodesub_panel','--format','{{.Label "com.docker.compose.service"}}|{{.State}}|{{.Status}}')
        for line in lines.splitlines():
            name,state,uptime=line.split('|',2)
            if name in ('nginx','nodesub'): result.append(dict(name=name,state=state,uptime=uptime[:100]))
    except (ValueError,subprocess.SubprocessError): pass
    return result

def status():
    tls=ROOT/'tls'
    cert=''
    if (tls/'fullchain.pem').exists():
        try: cert=capture('openssl','x509','-in',tls/'fullchain.pem','-noout','-enddate','-subject','-issuer')
        except subprocess.SubprocessError: cert='证书读取失败'
    try: docker=capture('docker','version','--format','{{.Server.Version}}')
    except subprocess.SubprocessError: docker='不可用'
    current=describe('rust-nodesub:managed-panel')
    local=describe('nodesub:ci')
    if not local.get('bundle') or local.get('id')==current.get('id') or (repository() and local.get('repo')!=repository()): local={}
    hashes={}
    for name in ['agent-key.pem','agent-amd64','agent-arm64']:
        f=ROOT/'artifacts'/name
        if f.is_file():
            hashes[name]=hashlib.sha256(f.read_bytes()).hexdigest()
    return dict(nonce=nonce,arch=ARCH,repo=repository(),current=current,local=local,
                latest=latest,containers=containers(),certificate=cert,auto=(tls/'auto').exists(),docker=docker,
                history=history,busy=lock.locked(),free=shutil.disk_usage(ROOT).free,hashes=hashes)

def event(op,state,target):
    history.insert(0,dict(at=int(time.time()),op=op,state=state,target=target))
    del history[30:]
    temp=STATE.with_suffix('.next')
    temp.write_text(json.dumps(history))
    temp.replace(STATE)

def perform(op,target):
    global latest
    try:
        time.sleep(1)
        with open('/run/nodesub-panel.lock','a') as guard:
            fcntl.flock(guard,fcntl.LOCK_EX|fcntl.LOCK_NB)
            if op=='check':
                if not repository(): raise ValueError()
                latest=fetch_release(repository(),'latest')[0]
            else:
                args=['/bin/sh',str(ROOT/'deploy/maintenance.sh'),op]
                if op=='upgrade':
                    repo=repository()
                    if not repo: raise ValueError()
                    tag,body=fetch_release(repo,'tags/'+target)
                    digests=[line.split('=',1)[1] for line in body.splitlines() if line.startswith('nodesub-'+ARCH+'=')]
                    if tag!=target or len(digests)!=1 or not re.fullmatch('sha256:[0-9a-f]{64}',digests[0]): raise ValueError()
                    ref='ghcr.io/'+repo+'@'+digests[0]
                    existed=bool(describe(ref))
                    subprocess.run(['docker','pull',ref],check=True,timeout=900,stdout=subprocess.DEVNULL)
                    info=describe(ref)
                    if not info.get('bundle') or info['repo']!=repo or info['version']!=target: raise ValueError()
                    args.append(info['id'])
                elif op=='local':
                    info=describe('nodesub:ci')
                    if info.get('id')!=target or not info['bundle']: raise ValueError()
                    if repository() and info['repo']!=repository(): raise ValueError()
                    args.append(target)
                elif op=='core': args.extend(target.split('/'))
                try:
                    subprocess.run(args,check=True,pass_fds=(guard.fileno(),))
                finally:
                    if op=='upgrade' and not existed:
                        subprocess.run(['docker','image','rm',ref],stdout=subprocess.DEVNULL,timeout=45)
        event(op,'完成',target)
    except Exception as err:
        print('maintenance failed',op,type(err).__name__,flush=True)
        event(op,'失败，请检查宿主机维护服务日志',target)
    finally: lock.release()

def handle(req):
    global nonce,last_start
    if req=={'op':'status'}: return status()
    op=req.get('op')
    target=req.get('target','')
    if set(req)-{'op','nonce','target'}: return {'error':'未知参数'}
    if op not in OPS or not isinstance(target,str) or len(target)>80: return {'error':'操作无效'}
    if op=='upgrade':
        if not VERSION.fullmatch(target) or not repository(): return {'error':'未绑定仓库或版本格式错误'}
    elif op=='local':
        if not re.fullmatch('sha256:[0-9a-f]{64}',target): return {'error':'无效本地版本'}
    elif op=='core':
        v,_,cpu=target.partition('/')
        if not VERSION.fullmatch(v) or cpu not in ('amd64','arm64'): return {'error':'核心参数无效'}
    elif target: return {'error':'多余参数'}
    if req.get('nonce')!=nonce: return {'error':'页面已过期，请刷新'}
    if time.monotonic()-last_start<5 or not lock.acquire(False): return {'error':'操作进行中，请稍后再试'}
    nonce=secrets.token_hex(24)
    last_start=time.monotonic()
    try:
        event(op,'已提交',target)
        threading.Thread(target=perform,args=(op,target),daemon=True).start()
    except Exception:
        lock.release()
        raise
    return {'queued':True}

class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        _,uid,_=struct.unpack('3i',self.connection.getsockopt(socket.SOL_SOCKET,socket.SO_PEERCRED,12))
        if uid not in (0,10001): return
        self.connection.settimeout(3)
        try:
            req=json.loads(self.rfile.readline(1024))
            result=handle(req) if isinstance(req,dict) else {'error':'格式无效'}
        except Exception:
            result={'error':'维护服务异常'}
        self.wfile.write(json.dumps(result,ensure_ascii=False).encode()+b'\n')

if __name__=='__main__':
    os.umask(0o077)
    if ROOT.resolve()!=ROOT or (ROOT/'.owner').read_text().strip()!='nodesub-panel-v1':
        raise SystemExit('invalid installation')
    if history and history[0]['state']=='已提交':
        event(history[0]['op'],'服务曾中断，请核对当前版本','')
    if (ROOT/'.previous').exists() and (ROOT/'.old-image').exists():
        try:
            with open('/run/nodesub-panel.lock','a') as guard:
                fcntl.flock(guard,fcntl.LOCK_EX|fcntl.LOCK_NB)
                subprocess.run(['/bin/sh',str(ROOT/'deploy/maintenance.sh'),'recover'],check=True,pass_fds=(guard.fileno(),))
            event('upgrade','已完成中断恢复','')
        except Exception: event('upgrade','中断恢复未完成，请检查主控服务','')
    SOCK.unlink(missing_ok=True)
    with socketserver.UnixStreamServer(str(SOCK),Handler) as service:
        os.chown(SOCK,0,10001)
        os.chmod(SOCK,0o660)
        service.serve_forever()
