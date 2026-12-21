#!/bin/sh
# Rust-NodeSub 主控。请在目标 Linux 服务器上从完整项目目录运行。
set -eu
umask 077
export LC_ALL=C
src=$(CDPATH='' cd -P "$(dirname "$0")" && pwd)
root=/opt/nodesub-panel
project=nodesub_panel
image=rust-nodesub:managed-panel
die(){ printf '错误：%s\n' "$*" >&2; exit 1; }
ask(){ printf '%s' "$1" >&2; IFS= read -r reply || exit 1; }
agree(){ ask "$1 [y/N] "; case "$reply" in y|Y) ;; *) die '已取消';; esac; }
has(){ command -v "$1" >/dev/null 2>&1; }
[ "$(id -u)" = 0 ] || die '请使用 root 在 Linux 服务器上执行'
[ "$(uname -s)" = Linux ] || die '仅支持 Linux'
[ -r /etc/os-release ] || die '无法识别发行版'
. /etc/os-release
case "$ID" in ubuntu|debian|alpine) ;; *) die '支持 Ubuntu、Debian、Alpine';; esac
case "$(uname -m)" in x86_64|aarch64) ;; *) die '需要 AMD64 或 ARM64';; esac
[ ! -L /opt ] && [ ! -L "$root" ] || die '拒绝使用符号链接部署目录'
unset COMPOSE_FILE COMPOSE_PROJECT_NAME COMPOSE_PROFILES COMPOSE_ENV_FILES COMPOSE_DISABLE_ENV_FILE
unset ADMIN_TOKEN DATA_KEY PUBLIC_URL SOURCE_HOSTS ALERT_WEBHOOK PANEL_PORT NODESUB_IMAGE
[ -z "${DOCKER_HOST:-}${DOCKER_CONTEXT:-}" ] || die '请使用本机默认 Docker，不支持远程或自定义上下文'
. "$src/deploy/runtime.sh"
. "$src/deploy/manager-service.sh"
env_check(){
 printf '系统 %s / %s\n' "$PRETTY_NAME" "$(uname -m)"
 df -h /
 for tool in curl openssl python3 sha256sum docker;do
  if has "$tool";then printf '已找到 %s\n' "$tool";else printf '缺少 %s\n' "$tool";fi
 done
 if has docker;then docker compose version || echo '缺少 Compose 插件';fi
}
deps(){
 env_check
 agree '允许刷新软件源索引、安装缺失依赖并按需启动 Docker？'
 if [ "$ID" = alpine ];then
  apk add --no-cache ca-certificates curl openssl python3 coreutils
  if ! has docker || ! docker compose version >/dev/null 2>&1;then
   apk add --no-cache docker docker-cli-compose
  fi
 else
  apt-get update
  apt-get install -y --no-upgrade ca-certificates curl openssl python3 coreutils
  if ! has docker || ! docker compose version >/dev/null 2>&1;then
   if apt-cache show docker-compose-v2 >/dev/null 2>&1;then
    if has docker;then apt-get install -y --no-remove docker-compose-v2
    else apt-get install -y --no-remove docker.io docker-compose-v2;fi
   elif has docker && apt-cache show docker-compose-plugin >/dev/null 2>&1;then
    apt-get install -y --no-remove docker-compose-plugin
   elif apt-cache show docker-compose 2>/dev/null | grep -Eq '^Version: ([0-9]+:)?[2-9][0-9]*\.';then
    apt-get install -y --no-remove docker-compose
   else
    agree '当前源缺少 Compose V2。允许添加 Docker 官方签名 APT 源？不会自动移除冲突包。'
    key=/etc/apt/keyrings/nodesub-docker.asc
    list=/etc/apt/sources.list.d/nodesub-docker.list
    [ ! -e "$key" ] && [ ! -e "$list" ] || die '已存在同名源文件，请先检查'
    mkdir -p /etc/apt/keyrings
    curl -fsS "https://download.docker.com/linux/$ID/gpg" -o "$key"
    chmod 644 "$key"
    printf 'deb [arch=%s signed-by=%s] https://download.docker.com/linux/%s %s stable\n' "$(dpkg --print-architecture)" "$key" "$ID" "$VERSION_CODENAME" > "$list"
    chmod 644 "$list"
    apt-get update
    if has docker;then apt-get install -y --no-remove docker-compose-plugin
    else apt-get install -y --no-remove docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin;fi
   fi
  fi
 fi
 [ "$(docker context show)" = default ] || die '请切回本机默认上下文'
 if ! docker info >/dev/null 2>&1;then
  if [ "$ID" = alpine ];then rc-update add docker default; rc-service docker start
  else systemctl enable --now docker;fi
 fi
 docker_local
}
initialize(){
 docker_local
 if [ -d "$root" ];then owned;[ -s "$root/.env" ] && [ -s "$root/base.yaml" ] || die '初始化未完成，请检查目录或选择卸载';return;fi
 [ -f "$src/compose.yaml" ] && [ -f "$src/deploy/panel-ip.yaml" ] || die '请从完整源码目录运行'
 [ -z "$(docker ps -aq --filter label=com.docker.compose.project=$project)" ] || die '存在同名容器项目'
 [ -z "$(docker volume ls -q --filter name=^nodesub_panel_state$)" ] || die '存在同名数据卷'
 [ -z "$(docker network ls -q --filter name=^nodesub_panel_default$)" ] || die '存在同名网络'
 if docker image inspect "$image" >/dev/null 2>&1;then die '存在同名镜像标签';fi
 mkdir -p /opt
 mkdir -m 700 "$root"
 echo nodesub-panel-v1 >"$root/.owner"
 mkdir -m 755 "$root/artifacts"
 sed '/^    build: \.$/d' "$src/compose.yaml" >"$root/base.yaml"
 cp "$src/deploy/panel-nginx.conf" "$root/panel-nginx.conf"
 chmod 644 "$root/panel-nginx.conf"
 printf 'ADMIN_TOKEN=%s\nDATA_KEY=%s\nNODESUB_IMAGE=%s\nSOURCE_HOSTS=\nALERT_WEBHOOK=\n' "$(openssl rand -hex 32)" "$(openssl rand -hex 32)" "$image" >"$root/.env"
 grep -Eq '^ADMIN_TOKEN=[a-f0-9]{64}$' "$root/.env"
 grep -Eq '^DATA_KEY=[a-f0-9]{64}$' "$root/.env"
}
pick_image(){
 echo '1. 使用本机已导入的 CI 镜像或其他可信镜像   2. 从当前完整源码构建   3. 使用已有托管镜像   4. 导入已核验的 CI 镜像包'
 ask '选择镜像来源 [1]：'
 case "$reply" in
  1|'') ask '已有镜像名称 [nodesub:ci]：'; ref=${reply:-nodesub:ci}
   case "$ref" in -*|*' '*) die '镜像名无效';; esac
   docker image inspect "$ref" >/dev/null || die '请先使用 docker load -i 导入可信 CI 镜像包'
   docker tag "$ref" "$image";;
  2) build_tag=rust-nodesub:build-$(openssl rand -hex 8)
     docker build -t "$build_tag" "$src"
     trap 'docker image rm "$build_tag" >/dev/null || :' EXIT
     ask '如同时更新 Agent，输入含两种架构及 .sha256 的 CI 目录（留空只更新主控）：'
     if [ -n "$reply" ];then
      bundle_dir=$(mktemp -d "$root/.bundle.XXXXXXXX")
      trap 'rm -rf -- "$bundle_dir";docker image rm "$build_tag" >/dev/null || :' EXIT
      for cpu in amd64 arm64;do
       cp "$reply/agent-$cpu" "$reply/agent-$cpu.sha256" "$bundle_dir/"
      done
      docker build --build-arg "BASE=$build_tag" -t "$image" -f "$src/deploy/bundle.Dockerfile" "$bundle_dir"
      rm -rf -- "$bundle_dir";trap - EXIT
     else docker tag "$build_tag" "$image";fi
     docker image rm "$build_tag" >/dev/null;trap - EXIT;;
  3) docker image inspect "$image" >/dev/null;;
  4) ask 'CI 镜像包路径（tar.gz）：'; bundle=$reply
     [ -f "$bundle" ] && [ -f "$bundle.sha256" ] || die '需要镜像包及配套 .sha256 文件'
     expected=$(awk 'NR==1 {print $1}' "$bundle.sha256")
     actual=$(sha256sum <"$bundle" | awk '{print $1}')
     [ -n "$actual" ] && [ "$actual" = "$expected" ] || die '镜像包摘要不符'
     echo "SHA256 $actual"
     agree '请独立核对可信 CI 摘要。允许导入该包并更新 nodesub:ci 标签？'
     loaded=$(docker load -i "$bundle")
     printf '%s\n' "$loaded" | grep -Fxq 'Loaded image: nodesub:ci' || die '镜像包缺少预期标签'
     docker tag nodesub:ci "$image";;
  *) die '选择无效';;
 esac
}
configure(){
 echo '1. 独立 Nginx 容器 + 域名 HTTPS'
 echo '2. IP 直连 HTTPS（主控直接加载证书）'
 echo '3. 自有反代（已有 HTTPS，后端仅 127.0.0.1:18080）'
 ask '选择访问方式：'; mode=$reply
 case "$mode" in 1|2|3) ;; *) die '选择无效';; esac
 ask '输入域名或 IP，不含协议、端口及方括号：'; host=$reply
 ask '公网 HTTPS 端口 [443]：'; port=${reply:-443}
 url=$(python3 - "$host" "$port" "$mode" <<'PY'
import ipaddress, re, sys
host, port, mode=sys.argv[1:]
if not re.fullmatch('[1-9][0-9]{0,4}',port) or int(port)>65535:
    sys.exit("无效端口")
try:
    ip=ipaddress.ip_address(host)
except ValueError:
    if mode=="2" or len(host)>253 or "." not in host or host.split(".")[-1].isdigit() or not all(
      re.fullmatch("[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?",x) for x in host.split(".")):
        sys.exit("请输入有效的小写完整域名或切换访问方式")
else:
    if mode=="1" or "%" in host or ip.is_unspecified or ip.is_multicast:
        sys.exit("IP 无效或模式不匹配")
    host=f"[{ip}]" if ip.version==6 else str(ip)
print("https://"+host+(":"+port if port!="443" else ""))
PY
 )
 host=$(python3 -c 'import sys,urllib.parse;print(urllib.parse.urlsplit(sys.argv[1]).hostname)' "$url")
 stage=$(mktemp -d "$root/.stage.XXXXXXXX")
 trap 'rm -rf -- "$stage"' EXIT
 mkdir -m 755 "$stage/tls"
 if [ "$mode" != 3 ];then
  echo '需要受客户端信任的公有 CA 完整证书链及无口令私钥，IP 证书须包含 IP SAN。'
  ask '证书方式 1. 自动申请并定时续期  2. 导入已有 PEM [1]：'
  case "$reply" in
   1|'') issue;;
   2) ask '完整证书链 PEM 路径：'; cert=$reply
      ask '私钥 PEM 路径：'; key=$reply;;
   *) die '证书方式无效';;
  esac
  prepare_tls
  echo "将发布 TCP $port，请核对端口占用、云防火墙和公网访问范围。"
 fi
 sed '/^PUBLIC_URL=/d;/^PANEL_PORT=/d' "$root/.env" >"$stage/.env"
 printf 'PUBLIC_URL=%s\nPANEL_PORT=%s\n' "$url" "$port" >>"$stage/.env"
 case "$mode" in
  1) sed '/^    ports:$/d;/127\.0\.0\.1:18080:8080/d' "$root/base.yaml" >"$stage/compose.yaml"
     cp "$src/deploy/panel-nginx.yaml" "$stage/entry.yaml";;
  2) sed "s/127.0.0.1:18080:8080/$port:8080/" "$root/base.yaml" >"$stage/compose.yaml"
     cp "$src/deploy/panel-ip.yaml" "$stage/entry.yaml";;
  3) cp "$root/base.yaml" "$stage/compose.yaml";echo 'services: {}' >"$stage/entry.yaml";;
 esac
 echo "入口 $url，变更地址后已安装 Agent 需重新绑定，旧订阅地址会失效。"
 agree '确认应用并启动？'
 if [ -f "$stage/tls/auto" ];then touch "$root/acme-managed";timer_on;fi
 old=$(mktemp -d "$root/.old.XXXXXXXX")
 for f in .env compose.yaml entry.yaml tls;do
  if [ -e "$root/$f" ];then mv "$root/$f" "$old/";fi
  mv "$stage/$f" "$root/"
 done
 if dc config --quiet && dc up -d --no-build --force-recreate --remove-orphans && healthy;then
  rm -rf -- "$old"
  if [ ! -f "$root/tls/auto" ];then timer_off;fi
  printf '主控地址 %s\n请用菜单查看管理员令牌，另行安全备份 %s/.env。\n' "$url" "$root"
  dc ps
 else
  for f in .env compose.yaml entry.yaml tls;do
   mv "$root/$f" "$stage/"
   if [ -e "$old/$f" ];then mv "$old/$f" "$root/";fi
  done
  if [ -f "$root/entry.yaml" ];then dc up -d --no-build --remove-orphans || echo '原配置启动失败，请检查容器状态';else
   (cd "$root";docker compose -p "$project" --env-file "$stage/.env" -f "$stage/compose.yaml" -f "$stage/entry.yaml" down) || echo '部分容器需检查'
  fi
  rmdir "$old"
  if [ ! -f "$root/tls/auto" ];then timer_off;fi
  die '启动或健康检查失败，已回退配置文件。请检查端口、镜像和 Docker 日志'
 fi
}
artifacts(){
 owned
 ask '核心稳定版本号（例如 v1.0.2）：'; tag=$reply
 ask '选择架构 amd64 或 arm64：'; arch=$reply
 case "$arch" in amd64|arm64) ;; *) die '架构无效';; esac
 tmp=$(mktemp -d "$root/.artifacts.XXXXXXXX")
 trap 'rm -rf -- "$tmp"' EXIT
 ask 'Agent 和 .sha256 目录（留空复用主控已发布的 Agent）：';dir=$reply
 if [ -z "$dir" ];then
  dir=$tmp/current
  mkdir "$dir"
  cp "$root/artifacts/agent-$arch" "$dir/"
  awk -v f="agent-$arch" '$2==f{print}' "$root/artifacts/SHA256SUMS" >"$dir/agent-$arch.sha256"
 fi
 python3 "$src/deploy/artifacts.py" "$tag" "$dir" --arch "$arch" --out "$tmp"
 agree '确认向同架构已绑定机器推送此 Agent，并替换新安装使用的核心？'
 cp "$dir/agent-$arch.sha256" "$tmp/"
 python3 "$src/deploy/publish.py" manual "$tmp" "$arch"

}
purge(){
 owned;docker_local
 echo "永久删除项目 $project 的主控、内置 Nginx、专用网络、数据库卷、安装包、密钥和 $root 全部内容，以及 $image 标签。"
 echo '不会删除源码、外部证书、远端 Agent、其他镜像标签、共享依赖、系统软件源或其他 Docker 项目。'
 docker ps -a --filter label=com.docker.compose.project=$project --format '{{.Names}} {{.Status}}'
 docker volume ls --filter label=com.docker.compose.project=$project
 du -sh "$root"
 ask '请先在目录外备份并停用远端节点。输入 DELETE nodesub_panel 确认：'
 [ "$reply" = 'DELETE nodesub_panel' ] || die '已取消'
 manager_remove
 timer_off
 if [ -f "$root/entry.yaml" ];then dc down --volumes;fi
 [ -z "$(docker ps -aq --filter label=com.docker.compose.project=$project)" ] || die '仍有容器，请核对归属'
 [ -z "$(docker volume ls -q --filter label=com.docker.compose.project=$project)" ] || die '数据卷仍存在，保留密钥和部署文件'
 [ -z "$(docker network ls -q --filter label=com.docker.compose.project=$project)" ] || die '仍有网络，保留部署文件'
 if [ -f "$root/.previous" ] && docker image inspect rust-nodesub:managed-previous >/dev/null 2>&1;then
  [ "$(cat "$root/.previous")" = "$(docker image inspect -f '{{.Id}}' rust-nodesub:managed-previous)" ] && docker image rm rust-nodesub:managed-previous || echo '回退标签已改变或被占用，予以保留'
 fi
 if docker image inspect "$image" >/dev/null 2>&1;then docker image rm "$image";fi
 python3 - "$root" <<'PY'
from pathlib import Path
import sys,shutil,re
p=Path(sys.argv[1])
if p.resolve()!=Path("/opt/nodesub-panel") or not shutil.rmtree.avoids_symlink_attacks:
    sys.exit("无法安全删除目录")
for row in Path("/proc/self/mountinfo").read_text().splitlines():
    mount=re.sub(r"\\([0-7]{3})",lambda m:chr(int(m[1],8)),row.split()[4])
    if mount==str(p) or mount.startswith(str(p)+"/"):
        sys.exit("目录下仍有挂载点，停止删除")
shutil.rmtree(p)
PY
 echo '主控已彻底卸载。'
}
run(){
 case "$1" in
  1) env_check;;
  2) deps;;
  3) for tool in openssl python3 curl docker;do has "$tool" || die '请先用菜单 2 安装依赖';done
     initialize
     [ ! -f "$root/entry.yaml" ] || die '已经部署，请使用 4 修改入口或 5 更新镜像'
     pick_image;manager_install;configure;finish_update;;
  4) ready;configure;;
  5) ready;manager_install
     for cfg in "$root/base.yaml" "$root/compose.yaml";do
      if ! grep -Fq './control:/control:ro' "$cfg";then
       sed -i '/artifacts:ro/a\      - ./control:/control:ro' "$cfg"
      fi
     done
     dc up -d --no-build --force-recreate;;
  6) ready;dc ps;grep '^PUBLIC_URL=' "$root/.env";;
  7) ready;dc up -d --no-build --force-recreate;read_entry;if [ -f "$root/tls/auto" ];then renew_panel;fi;healthy;;
  8) ready;dc stop;;
  9) ready;dc logs --tail=80;;
  10) owned;agree '确认在当前终端显示管理员令牌？';grep '^ADMIN_TOKEN=' "$root/.env";;
  11) artifacts;;
  12) purge;;
  renew) ready;renew_panel;;
  *) die '无效选项';;
 esac
}
if [ "${1:-}" = --action ];then
 case "$2" in 1|2) run "$2";exit;; esac
 has python3 || die '请先安装 Python 3'
 exec python3 -c '
import fcntl,os,sys
fd=os.open("/run/nodesub-panel.lock",os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW,0o600)
try: fcntl.flock(fd,fcntl.LOCK_EX|fcntl.LOCK_NB)
except BlockingIOError: sys.exit("另一管理或续期任务正在运行")
os.set_inheritable(fd,True)
os.execvp("sh",["sh",sys.argv[1],"--locked",sys.argv[2]])' "$src/install.sh" "$2"
fi
if [ "${1:-}" = --locked ];then
 if [ -d "$root/tls.previous" ];then
  owned
  if [ -d "$root/tls" ];then mv "$root/tls" "$(mktemp -d "$root/.interrupted.XXXXXXXX")/candidate";fi
  mv "$root/tls.previous" "$root/tls"
  ready;dc up -d --no-build --force-recreate
 fi
 run "$2";exit
fi
while :;do
 cat <<'MENU'

══════════ Rust-NodeSub 主控管理 ══════════
  1. 检查系统环境          2. 安装缺失依赖
  3. 安装部署主控          4. 修改入口或更换证书
  5. 修复面板维护服务          6. 查看状态及地址
  7. 启动或重建容器        8. 停止服务
  9. 查看最近日志         10. 查看管理员令牌
 11. 离线导入 Agent    12. 彻底卸载主控和数据
  0. 退出    日常更新、续期、同步请进入主控维护页
MENU
 ask '请输入序号：'
 [ "$reply" != 0 ] || exit 0
 sh "$src/install.sh" --action "$reply" || echo '操作未完成，请检查上方提示。'
done
