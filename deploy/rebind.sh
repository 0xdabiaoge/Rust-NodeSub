#!/bin/sh
set -eu
umask 077
[ "$(id -u)" = 0 ] && [ "$#" = 2 ] || exit 1
cd /opt/rust-nodesub
[ -x bin/nodesub-agent ] && [ -x bin/nodesub-biao-box ] && [ -f .managed ] || exit 1
[ ! -L token.next ] || exit 1
case "$1" in https://*) ;; *) exit 1;; esac
[ "$(cat endpoint)" = "wss://${1#https://}/ws/$2" ] || { echo '仅允许原主控和服务器 ID'; exit 1; }
read -r ticket
case "$ticket" in *[!a-f0-9]*|'') exit 1;; esac
printf '{"ticket":"%s"}' "$ticket" | curl -fsS --max-time 30 -H 'Content-Type: application/json' --data-binary @- "$1/enroll/$2" | sed -n 's/^{"token":"\([a-f0-9]*\)"}$/\1/p' >token.next
[ "$(wc -c <token.next)" -eq 65 ] || exit 1
mv token.next token
if [ -d /run/systemd/system ]; then
 systemctl daemon-reload
 systemctl enable nodesub-core nodesub-agent
 systemctl restart nodesub-agent
else
 for name in nodesub-agent nodesub-core;do
  if [ ! -L "/etc/runlevels/default/$name" ];then rc-update add "$name" default;fi
 done
 rc-service nodesub-agent restart
fi
printf '%s\n' ready >.installation
