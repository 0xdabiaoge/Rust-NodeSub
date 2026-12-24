#!/bin/sh
set -eu
umask 077
fail(){ echo "$1" >&2; exit 1; }
[ "$(id -u)" = 0 ] || fail '需要 root'
[ "$#" = 2 ] || fail '参数为主控地址和服务器 ID，注册凭据由标准输入提供'
origin=$1
server=$2
case "$origin" in https://*) ;; *) fail '必须使用 HTTPS';; esac
case "$server" in *[!a-f0-9-]*|'') fail '服务器 ID 无效';; esac
read -r ticket
case "$ticket" in *[!a-f0-9]*|'') fail '凭据无效';; esac
. /etc/os-release
case "$ID" in ubuntu|debian) [ -d /run/systemd/system ] || fail '需要 systemd'; init=systemd;; alpine) command -v rc-service >/dev/null || fail '需要 OpenRC';init=openrc;; *) fail '不支持的系统';; esac
case "$(uname -m)" in x86_64) arch=amd64;; aarch64) arch=arm64;; *) fail '不支持的架构';; esac
for tool in curl sha256sum awk sed openssl grep chgrp; do command -v "$tool" >/dev/null || fail "缺少 $tool"; done
home=/opt/rust-nodesub
for path in "$home" /etc/systemd/system/nodesub-agent.service /etc/systemd/system/nodesub-core.service /etc/init.d/nodesub-agent /etc/init.d/nodesub-core; do
 [ ! -e "$path" ] && [ ! -L "$path" ] || fail "已有 $path，停止安装"
done
if [ "$init" = systemd ]; then
 for svc in nodesub-core nodesub-agent; do
  if systemctl cat "$svc.service" >/dev/null 2>&1; then fail "已有 $svc 服务"; fi
 done
fi
reuse=no
if id nodesubcore >/dev/null 2>&1;then
 [ -f /opt/.nodesub-retired-account ] && [ ! -L /opt/.nodesub-retired-account ] && [ "$(stat -c %u /opt/.nodesub-retired-account)" = 0 ] && [ "$(cat /opt/.nodesub-retired-account)" = "$(id -u nodesubcore):$(id -g nodesubcore)" ] && [ "$(id -gn nodesubcore)" = nodesubcore ] && [ "$(id -u nodesubcore)" != 0 ] || fail '专用用户已存在，请核实归属'
 reuse=yes
fi
if [ "$reuse" = no ] && grep -q '^nodesubcore:' /etc/group;then fail '专用组已存在，请核实归属';fi
[ ! -L /opt ] || fail '请核实 /opt 目录'
if [ ! -d /opt ];then mkdir -m 755 /opt;fi
tmp=$(mktemp -d /opt/.nodesub-install.XXXXXXXX)
trap 'rm -f "$tmp/agent-$arch" "$tmp/core-$arch" "$tmp/SHA256SUMS" "$tmp/verified" "$tmp/token" "$tmp/agent-key.pem" "$tmp/retire.sh" "$tmp/certificates.sh"; rmdir "$tmp"' EXIT
cd "$tmp"
for name in SHA256SUMS "agent-$arch" "core-$arch"; do
 curl -fsS --max-time 180 "$origin/artifact/$name" -o "$name"
done
for name in "agent-$arch" "core-$arch"; do
 awk -v f="$name" '$2==f && length($1)==64 {print $1"  "f;ok=1} END{if(!ok)exit 1}' SHA256SUMS >verified
 sha256sum -c verified
done
chmod 700 "agent-$arch" "core-$arch"
code=$(curl -sS --max-time 30 -w '%{http_code}' "$origin/artifact/agent-key.pem" -o agent-key.pem)
case "$code" in
 200) openssl pkey -pubin -in agent-key.pem -noout || fail '升级公钥不正确';;
 404) rm -f agent-key.pem;echo '未发布升级公钥，本次安装不支持自动更新';;
 *) fail '无法读取升级公钥';;
esac
curl -fsS --max-time 30 "$origin/agent-retire" -o retire.sh
curl -fsS --max-time 30 "$origin/agent-certs" -o certificates.sh
for script in retire.sh certificates.sh;do
 grep -qx '#!/bin/sh' "$script" || fail '管理脚本下载异常'
 chmod 700 "$script"
done

mkdir "$home"
printf '%s\n' nodesub-v1 >"$home/.managed"
printf '%s\n' installing >"$home/.installation"
if [ "$reuse" = no ];then
if [ "$init" = systemd ]; then
 useradd --system --user-group --no-create-home --shell /usr/sbin/nologin nodesubcore
else
 addgroup -S nodesubcore
 adduser -S -D -H -s /sbin/nologin -G nodesubcore nodesubcore
fi
else
 rm -f /opt/.nodesub-retired-account
fi
printf '%s:%s\n' "$(id -u nodesubcore)" "$(id -g nodesubcore)" >"$home/.account"
mv retire.sh certificates.sh "$home/"
if [ -f agent-key.pem ];then mv agent-key.pem "$home/";fi
mkdir "$home/bin" "$home/certs" "$home/runtime"
chmod 711 "$home" "$home/bin" "$home/certs"
chown nodesubcore "$home/runtime"
mv "agent-$arch" "$home/bin/nodesub-agent"
mv "core-$arch" "$home/bin/nodesub-biao-box"
chmod 700 "$home/bin/nodesub-agent"
chmod 755 "$home/bin/nodesub-biao-box"
# Multi-core launcher (switches on core.kind written by agent)
if [ -f nodesub-run-core ]; then
  mv nodesub-run-core "$home/bin/nodesub-run-core"
else
  cat >"$home/bin/nodesub-run-core" <<'WRAP'
#!/bin/sh
set -eu
HOME_DIR="/opt/rust-nodesub"
KIND=$(tr -d " 	
" <"$HOME_DIR/core.kind" 2>/dev/null || echo biao-box)
CFG="$HOME_DIR/core.json"
RUNTIME="$HOME_DIR/runtime"
case "$KIND" in
  xray) exec "$HOME_DIR/bin/nodesub-xray" run -c "$CFG" ;;
  sing-box) exec "$HOME_DIR/bin/nodesub-sing-box" run -D "$RUNTIME" -c "$CFG" ;;
  *) exec "$HOME_DIR/bin/nodesub-biao-box" run -D "$RUNTIME" -c "$CFG" ;;
esac
WRAP
fi
chmod 755 "$home/bin/nodesub-run-core"
printf 'biao-box
' >"$home/core.kind"
"$home/bin/nodesub-agent" --check-core || fail '核心识别失败'
printf 'wss://%s/ws/%s\n' "${origin#https://}" "$server" >"$home/endpoint"
cd "$home"
for role in core agent;do
 user=root
 cmd=$home/bin/nodesub-agent
 args=''
 if [ "$role" = core ];then
  user=nodesubcore
  cmd=$home/bin/nodesub-run-core
  args=""
 fi
 if [ "$init" = systemd ];then
  unit="/etc/systemd/system/nodesub-$role.service"
  cat >"$unit" <<EOF
[Unit]
Description=NodeSub $role
After=network-online.target
Wants=network-online.target
[Service]
Type=simple
User=$user
WorkingDirectory=$home
ExecStart=$cmd $args
Restart=on-failure
RestartSec=8
UMask=0077
NoNewPrivileges=yes
[Install]
WantedBy=multi-user.target
EOF
  if [ "$role" = core ] && [ "${NODESUB_LOW_PORTS:-0}" = 1 ];then
   printf '\n[Service]\nAmbientCapabilities=CAP_NET_BIND_SERVICE\nCapabilityBoundingSet=CAP_NET_BIND_SERVICE\n' >>"$unit"
   touch "$home/.low-ports"
  fi
  chmod 644 "$unit"
 else
  unit="/etc/init.d/nodesub-$role"
  cat >"$unit" <<EOF
#!/sbin/openrc-run
command="$cmd"
command_args="$args"
command_user="$user"
directory="$home"
supervisor=supervise-daemon
respawn_delay=8
depend() { need net; }
EOF
  chmod 755 "$unit"
 fi
done
printf '{"ticket":"%s"}' "$ticket" | curl -fsS --max-time 30 -H 'Content-Type: application/json' --data-binary @- "$origin/enroll/$server" | sed -n 's/^{"token":"\([a-f0-9]*\)"}$/\1/p' >"$tmp/token"
[ "$(wc -c <"$tmp/token")" -eq 65 ] || fail '注册失败，保留安装状态。核对绑定后用重新绑定命令继续'
mv "$tmp/token" "$home/token"
if [ "$init" = systemd ];then
 systemctl daemon-reload
 systemctl enable nodesub-core nodesub-agent
 systemctl start nodesub-agent
else
 rc-update add nodesub-core default
 rc-update add nodesub-agent default
 rc-service nodesub-agent start
fi
printf '%s\n' ready >"$home/.installation"
echo 'Agent 已启动，请在主控查看配置回执'
