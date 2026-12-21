#!/bin/sh
# Only operate on the marked local installation.
set -eu
umask 077
fail(){ echo "$1" >&2;exit 1; }
[ "$(id -u)" = 0 ] || fail '请使用 root'
case "${1:-}" in
 --archive|--purge) action=$1;;
 *) echo '1. 退役并保留归档  2. 彻底卸载本机 Agent 和核心  0. 取消'
    read -r choice
    case "$choice" in 1) action=--archive;; 2) action=--purge;; *) exit 0;; esac;;
esac
home=/opt/rust-nodesub
[ ! -L /opt ] && [ ! -L "$home" ] && [ -d "$home" ] || exit 1
[ "$(stat -c %u "$home")" = 0 ] && [ "$(cat "$home/.managed")" = nodesub-v1 ] || exit 1
[ ! -L "$home/.managed" ] && [ "$(stat -c %u "$home/.managed")" = 0 ] || fail '安装标识异常'
no_mounts(){
 awk -v p="$home" '$5==p || index($5,p"/")==1 {bad=1} END{exit bad+0}' /proc/self/mountinfo || fail '目录包含挂载点，停止卸载'
}
no_mounts
uid=$(id -u nodesubcore)
gid=$(id -g nodesubcore)
[ "$uid" != 0 ] && [ "$gid" != 0 ] && [ "$(id -gn nodesubcore)" = nodesubcore ] || fail '专用账户异常'
if [ "$action" = --purge ];then
 [ -f "$home/.account" ] && [ ! -L "$home/.account" ] && [ "$(stat -c %u "$home/.account")" = 0 ] && [ "$(cat "$home/.account")" = "$uid:$gid" ] || fail '缺少或不匹配专用账户标识，请使用归档模式并人工核实旧版安装'
 awk -F: -v u="$uid" -v g="$gid" '$1=="nodesubcore" && $3==u && $4==g && $7~/\/nologin$/ {ok=1;next} $3==u || $4==g {bad=1} END{exit (!ok||bad)}' /etc/passwd || fail '账户或组已被复用'
 awk -F: -v g="$gid" '$1=="nodesubcore" && $3==g && ($4==""||$4=="nodesubcore"){ok=1} END{exit !ok}' /etc/group || fail '专用组已被复用'
fi
managed_job=/etc/periodic/hourly/nodesub-agent-acme
for job in /etc/crontab /etc/crontabs/root /var/spool/cron/crontabs/root /etc/cron.d/* /etc/periodic/*/*;do
 if [ "$job" = "$managed_job" ] && [ ! -L "$job" ] && grep -Fxq '# nodesub-agent-acme-v1' "$job";then continue;fi
 if [ -f "$job" ] && grep -Fq "$home/" "$job";then fail "检测到额外计划任务，请先解除 $job 中本项目的任务";fi
done
init=openrc
[ ! -d /run/systemd/system ] || init=systemd
for role in agent core;do
 if [ "$init" = systemd ];then unit="/etc/systemd/system/nodesub-$role.service";else unit="/etc/init.d/nodesub-$role";fi
 if [ "$role" = core ];then binary=nodesub-biao-box;else binary=nodesub-agent;fi
 [ -f "$unit" ] && [ ! -L "$unit" ] && [ "$(stat -c %u "$unit")" = 0 ] && grep -Fq "$home/bin/$binary" "$unit" || { echo "Unmanaged unit: $unit";exit 1; }
 if [ "$init" = systemd ];then
  [ "$(systemctl show -p FragmentPath --value "nodesub-$role.service")" = "$unit" ] && [ -z "$(systemctl show -p DropInPaths --value "nodesub-$role.service")" ] || fail '服务存在自定义覆盖，请先核实'
 fi
done
if [ -e /etc/systemd/system/nodesub-renew.timer ];then
 grep -Fq 'Description=NodeSub ACME' /etc/systemd/system/nodesub-renew.timer && grep -Fq "$home/certificates.sh" /etc/systemd/system/nodesub-renew.service || fail '续期任务归属不明'
fi
if [ "$action" = --purge ];then
 echo "永久删除本机 nodesub-agent、nodesub-core、专用账户 nodesubcore、$home 下全部配置、密钥、账本和证书。不会删除主控记录及旧归档。"
 printf '确认先在面板停用节点并等待回执。输入 DELETE nodesub-agent 继续：'
 IFS= read -r confirm
 [ "$confirm" = 'DELETE nodesub-agent' ] || fail '已取消'
fi
mkdir "$home/.acme-running" || fail '证书任务未结束，请核实后再卸载'
trap 'if [ -d "$home/.acme-running" ];then rmdir "$home/.acme-running";fi' EXIT
cd /
archive=$(mktemp -d /opt/nodesub-retired.XXXXXXXX)
if [ -f "$managed_job" ] && [ ! -L "$managed_job" ] && grep -Fxq '# nodesub-agent-acme-v1' "$managed_job";then mv "$managed_job" "$archive/";fi
if [ "$init" = systemd ];then
 if [ -f /etc/systemd/system/nodesub-renew.service ] && grep -Fq "$home/certificates.sh" /etc/systemd/system/nodesub-renew.service;then
  if [ -f /etc/systemd/system/nodesub-renew.timer ];then
   systemctl disable --now nodesub-renew.timer
   mv /etc/systemd/system/nodesub-renew.timer "$archive/"
  fi
  systemctl stop nodesub-renew.service
  mv /etc/systemd/system/nodesub-renew.service "$archive/"
 fi
 systemctl disable --now nodesub-agent.service nodesub-core.service
 for role in agent core;do mv "/etc/systemd/system/nodesub-$role.service" "$archive/";done
 systemctl daemon-reload
else
 for role in agent core;do
  if rc-service "nodesub-$role" status >/dev/null 2>&1;then rc-service "nodesub-$role" stop;fi
  if [ -L "/etc/runlevels/default/nodesub-$role" ];then rc-update del "nodesub-$role" default;fi
  mv "/etc/init.d/nodesub-$role" "$archive/"
 done
fi
no_mounts
mv "$home" "$archive/install"
trap - EXIT
rmdir "$archive/install/.acme-running"
if [ "$action" = --purge ];then
 echo "服务已停用，若清理中断，请检查 $archive"
 if [ "$init" = systemd ];then
  userdel nodesubcore
  if grep -q '^nodesubcore:' /etc/group;then groupdel nodesubcore;fi
 else
  deluser nodesubcore
  if grep -q '^nodesubcore:' /etc/group;then delgroup nodesubcore;fi
 fi
 [ ! -L "$archive" ] && [ "$(stat -c %u "$archive")" = 0 ] && [ "$(cat "$archive/install/.managed")" = nodesub-v1 ] || fail '归属校验失败'
 case "$archive" in /opt/nodesub-retired.????????) rm -rf -- "$archive";; *) fail '路径异常';; esac
 echo '本机 Agent 已卸载。请在主控撤销绑定。'
 exit 0
fi
printf '%s:%s\n' "$(id -u nodesubcore)" "$(id -g nodesubcore)" > /opt/.nodesub-retired-account
echo "Archived $archive. Revoke binding and review scheduled jobs separately. Dedicated system account retained."
