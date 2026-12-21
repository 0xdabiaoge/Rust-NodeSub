#!/bin/sh
set -eu
umask 077
root=/opt/nodesub-panel
src=$root
project=nodesub_panel
image=rust-nodesub:managed-panel
die(){ echo "$*" >&2;exit 1; }
. /etc/os-release
. "$root/deploy/runtime.sh"
ready
read_entry
update_panel(){
 ready;read_entry
 current=$(dc ps -aq nodesub)
 [ -n "$current" ] || die '请先创建主控容器'
 old_id=$(docker inspect --format '{{.Image}}' "$current")
 if [ -f "$root/.previous" ] || [ -f "$root/.old-image" ];then
  healthy || die '请先恢复旧主控'
  finish_update
 fi
 if docker image inspect rust-nodesub:managed-previous >/dev/null 2>&1;then die '存在其他回退标签，拒绝覆盖';fi
 printf '%s\n' "$1" | grep -Eq '^sha256:[0-9a-f]{64}$' || die '无效镜像'
 [ "$old_id" != "$1" ] || { finish_update; return; }
 echo "$old_id" >"$root/.old-image"
 echo "$old_id" >"$root/.previous"
 docker tag "$old_id" rust-nodesub:managed-previous
 docker tag "$1" "$image"
 if dc up -d --no-build --force-recreate && healthy;then
  finish_update
  echo '主控升级完成，已清理项目旧版。离线 Agent 将在重连后获取目标版本'
 else
  docker tag "$old_id" "$image"
  dc up -d --no-build --force-recreate
  healthy || die '旧镜像健康检查失败，请核对数据库兼容性'
  docker image rm rust-nodesub:managed-previous
  rm -f "$root/.old-image" "$root/.previous"
  die '更新失败，已恢复原镜像'
 fi
}
case "$1" in
 recover)
  old_id=$(cat "$root/.previous")
  [ "$old_id" = "$(cat "$root/.old-image")" ] && [ "$old_id" = "$(docker image inspect --format '{{.Id}}' rust-nodesub:managed-previous)" ] || die '旧镜像身份不匹配'
  active=$(dc ps -q nodesub)
  if [ -n "$active" ] && [ "$(docker inspect -f '{{.Image}}' "$active")" = "$(docker image inspect -f '{{.Id}}' "$image")" ] && healthy;then
   finish_update
  else
   docker tag "$old_id" "$image"
   dc up -d --no-build --force-recreate
   healthy
   docker image rm rust-nodesub:managed-previous
   rm -f "$root/.previous" "$root/.old-image"
  fi;;
 upgrade|local) update_panel "$2";;
 restart) dc up -d --force-recreate --no-build;healthy;;
 renew) [ -f "$root/tls/auto" ] || die '当前主控未使用自动证书';renew_panel;;
 sync) healthy;finish_update;;
 core)
  case "$3" in amd64|arm64) ;; *) exit 1;; esac
  tmp=$(mktemp -d "$root/.core.XXXXXXXX")
  trap 'rm -rf -- "$tmp"' EXIT
  mkdir "$tmp/current"
  cp "$root/artifacts/agent-$3" "$tmp/current/"
  awk -v f="agent-$3" '$2==f{print}' "$root/artifacts/SHA256SUMS" >"$tmp/current/agent-$3.sha256"
  python3 "$root/deploy/artifacts.py" "$2" "$tmp/current" --arch "$3" --out "$tmp"
  cp "$tmp/current/agent-$3.sha256" "$tmp/"
  python3 "$root/deploy/publish.py" manual "$tmp" "$3";;
 *) die '无效操作';;
esac
