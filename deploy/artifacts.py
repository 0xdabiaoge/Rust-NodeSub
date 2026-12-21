"""Prepare the read-only installation directory on CI or an independent server."""
from pathlib import Path
from urllib.request import urlopen
from hashlib import sha256
import argparse
import json
import re
import io
import tarfile

cli=argparse.ArgumentParser()
cli.add_argument("version")
cli.add_argument("agent_dir",type=Path)
cli.add_argument("--arch",choices=["amd64","arm64"],required=True)
cli.add_argument("--out",type=Path,default=Path("artifacts"))
args=cli.parse_args()
if not re.fullmatch(r"v[\d]{1,6}\.[\d]{1,6}\.[\d]{1,6}",args.version):
    cli.error("Expected stable vX.Y.Z tag")
repo="0xdabiaoge/sblite-core"
with urlopen(f"https://api.github.com/repos/{repo}/releases/tags/{args.version}",timeout=30) as response:
    meta=json.load(response)
if meta["tag_name"]!=args.version or meta["prerelease"] or meta["draft"]:
    raise ValueError("Expected stable release")
name=f"biao-box-linux-{args.arch}.tar.gz"
asset=next(a for a in meta["assets"] if a["name"]==name)
with urlopen(f"https://github.com/{repo}/releases/download/{args.version}/{name}",timeout=90) as response:
    archive=response.read(100000001)
if len(archive)>100000000 or "sha256:"+sha256(archive).hexdigest()!=asset["digest"]:
    raise ValueError("Invalid release")
with tarfile.open(fileobj=io.BytesIO(archive),mode="r:gz") as tar:
    member=next(m for m in tar if m.isfile() and Path(m.name).name=="biao-box")
    if member.size>200000000:
        raise ValueError("Core too large")
    core=tar.extractfile(member).read()
agent_path=args.agent_dir/f"agent-{args.arch}"
agent=agent_path.read_bytes()
if sha256(agent).hexdigest()!=agent_path.with_suffix(".sha256").read_text().split()[0]:
    raise ValueError("Agent checksum mismatch")
out=args.out
out.mkdir(parents=True,exist_ok=True)
for filename,data in [(agent_path.name,agent),(f"core-{args.arch}",core)]:
    if not data.startswith(b"\x7fELF") or int.from_bytes(data[18:20],"little")!=dict(amd64=62,arm64=183)[args.arch]:
        raise ValueError("Unexpected architecture")
    path=out/filename
    with path.open("xb") as file:
        file.write(data)
    path.chmod(0o644)
manifest=out/"SHA256SUMS"
lines=[f"{sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in sorted(out.iterdir()) if re.fullmatch(r"(agent|core)-(amd64|arm64)",p.name)]
tmp=out/"SHA256SUMS.tmp"
with tmp.open("x") as f:
    f.writelines(lines)
tmp.chmod(0o644)
tmp.replace(manifest)
