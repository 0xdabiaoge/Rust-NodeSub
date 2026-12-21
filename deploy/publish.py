"""Publish trusted Agent binaries, signed outside the controller container."""
from pathlib import Path
import hashlib, json, os, subprocess, sys, tempfile, time

root = Path("/opt/nodesub-panel")
out = root / "artifacts"
key = root / "update-key.pem"
pub = out / "agent-key.pem"
arches = {"amd64":62, "arm64":183}

def require(ok, why):
    if not ok:
        raise SystemExit(why)

def command(*args, data=None):
    return subprocess.run(args,input=data,stdout=subprocess.PIPE,check=True).stdout

def digest(blob):
    return hashlib.sha256(blob).hexdigest()

def write(path, blob, mode=0o644):
    tmp=path.with_name(".publish-"+path.name)
    tmp.unlink(missing_ok=True)
    with tmp.open("xb") as f:
        f.write(blob)
        os.fchmod(f.fileno(), mode)
        f.flush()
        os.fsync(f.fileno())
    tmp.replace(path)

require(root.resolve()==root and out.resolve()==out and (root/".owner").read_text().strip()=="nodesub-panel-v1","部署目录异常")
require(not key.is_symlink() and not pub.is_symlink(),"密钥路径异常")
if not key.exists():
    require(not pub.exists() and not list(out.glob("update-*.json")),"升级私钥丢失，请恢复备份")
    write(key, command("openssl","genpkey","-algorithm","EC","-pkeyopt","ec_paramgen_curve:prime256v1"),0o600)
public=command("openssl","pkey","-in",key,"-pubout")
require(not pub.exists() or pub.read_bytes()==public,"升级密钥不匹配")
write(pub,public)

def publish(folder, selected):
    changes=[]
    for arch in selected:
        name="agent-"+arch
        path=folder/name
        require(not path.is_symlink() and path.is_file() and 64<path.stat().st_size<=100_000_000,"Agent 文件异常")
        blob=path.read_bytes()
        sha=digest(blob)
        require(blob[:6]==b"\x7fELF\x02\x01" and int.from_bytes(blob[18:20],"little")==arches[arch],"架构不符")
        checksum=folder/(name+".sha256")
        require(not checksum.is_symlink() and checksum.is_file() and checksum.stat().st_size<=512,"摘要文件异常")
        require(sha==checksum.read_text().split()[0],"Agent 摘要不符")
        manifest=out/("update-"+arch+".json")
        prev=json.loads(manifest.read_bytes()) if manifest.exists() else {}
        if prev.get("sha256")==sha and (out/name).exists() and digest((out/name).read_bytes())==sha:
            text=f"nodesub-agent-v1 {arch} {prev['serial']} {sha}".encode()
            with tempfile.NamedTemporaryFile(dir=root) as f:
                f.write(bytes(prev["signature"]))
                f.flush()
                if subprocess.run(["openssl","dgst","-sha256","-verify",pub,"-signature",f.name],input=text,capture_output=True).returncode==0:
                    continue
        serial=max(int(time.time()),prev.get("serial",0)+1)
        raw=f"nodesub-agent-v1 {arch} {serial} {sha}".encode()
        sig=command("openssl","dgst","-sha256","-sign",key,data=raw)
        record=dict(arch=arch,serial=serial,sha256=sha,signature=list(sig))
        changes.append((name,blob,manifest,json.dumps(record).encode()))
    for name,blob,_,_ in changes:
        write(out/name,blob)
    sums="".join(f"{digest(p.read_bytes())}  {p.name}\n" for arch in arches for kind in ("agent","core")
                 for p in [out/f"{kind}-{arch}"] if p.is_file())
    write(out/"SHA256SUMS",sums.encode())
    for name,_,manifest,record in changes:
        write(manifest,record)
        print("已发布",name,json.loads(record)["sha256"][:12])
    if not changes:
        print("Agent 内容没有变化")

mode,arg=sys.argv[1:3]
if mode=="image":
    labels=json.loads(command("docker","inspect","--format","{{json .Config.Labels}}",arg))
    if labels.get("org.nodesub.agents")=="v1":
        with tempfile.TemporaryDirectory(prefix=".publish-",dir=root) as tmp:
            image=command("docker","inspect","--format","{{.Image}}",arg).decode().strip()
            frozen=command("docker","create","--network","none",image).decode().strip()
            try:
                command("docker","cp",frozen+":/opt/agents/.",tmp)
            finally:
                command("docker","rm","-v",frozen)
            publish(Path(tmp),arches)
    else:
        print("此镜像未捆绑 Agent，保留当前发布版本，可通过菜单 11 单独发布")
elif mode=="manual":
    arch=sys.argv[3]
    require(arch in arches,"架构无效")
    source=Path(arg)
    if (source/f"core-{arch}").is_file():
        write(out/f"core-{arch}",(source/f"core-{arch}").read_bytes())
    publish(source,[arch])
else:
    raise SystemExit("未知发布方式")
