#!/bin/sh
# Run explicitly on an enrolled Linux test server. Never receives DNS credentials from the controller.
set -eu
umask 077
[ "$(id -u)" = 0 ] || exit 1
cd /opt/rust-nodesub
[ -x bin/nodesub-agent ] || exit 1
mkdir .acme-running || { echo '上一次证书任务未结束，请核实 .acme-running';exit 1; }
trap 'rmdir .acme-running' EXIT
base=/opt/rust-nodesub/acme
mkdir -p "$base/config" "$base/work" "$base/logs"
command -v certbot >/dev/null
command -v openssl >/dev/null
cert() {
 certbot "$@" --config-dir "$base/config" --work-dir "$base/work" --logs-dir "$base/logs" --non-interactive
}
schedule(){
 if [ -d /run/systemd/system ];then
  for ext in service timer;do
   file="/etc/systemd/system/nodesub-renew.$ext"
   [ ! -L "$file" ] || exit 1
   if [ -e "$file" ];then
    grep -q '^Description=.*NodeSub ACME' "$file" || { echo "同名服务 $file";exit 1; }
    if [ "$ext" = service ];then grep -Fq '/opt/rust-nodesub/certificates.sh renew' "$file" || exit 1;fi
   elif systemctl cat "nodesub-renew.$ext" >/dev/null 2>&1;then echo "同名服务 $file";exit 1;fi
  done
  cat >/etc/systemd/system/nodesub-renew.service <<'EOF'
[Unit]
Description=Renew NodeSub ACME certificates
After=network-online.target
[Service]
Type=oneshot
ExecStart=/bin/sh /opt/rust-nodesub/certificates.sh renew
EOF
  cat >/etc/systemd/system/nodesub-renew.timer <<'EOF'
[Unit]
Description=NodeSub ACME renewal
[Timer]
OnCalendar=*-*-* 00,06,12,18:00:00
RandomizedDelaySec=15min
Persistent=true
[Install]
WantedBy=timers.target
EOF
  systemctl daemon-reload
  systemctl enable --now nodesub-renew.timer
 else
  job=/etc/periodic/hourly/nodesub-agent-acme
  [ ! -L "$job" ] || exit 1
  if [ -e "$job" ];then grep -Fxq '# nodesub-agent-acme-v1' "$job" || exit 1;fi
  grep -Eq '^[^#].*run-parts[[:space:]]+/etc/periodic/hourly' /etc/crontabs/root || exit 1
  cat >"$job" <<'EOF'
#!/bin/sh
# nodesub-agent-acme-v1
case "$(date +%H)" in 01|07|13|19) exec /bin/sh /opt/rust-nodesub/certificates.sh renew;; esac
EOF
  chmod 700 "$job"
  rc-update add crond default
  rc-service crond status >/dev/null 2>&1 || rc-service crond start
 fi
}
case "${1:-}" in
 issue)
  [ "$#" = 4 ] || { echo 'issue DOMAIN EMAIL cloudflare|standalone|ip'; exit 1; }
  domain=$2
  method=$4
  if [ "$method" = ip ];then
   case "$domain" in ''|*[!0-9a-fA-F:.]*) echo '请输入合法公网 IP';exit 1;; esac
   certbot --help all >"$base/options"
   grep -q -- '--ip-address' "$base/options" || { echo 'IP 模式需支持 --ip-address 的 Certbot，建议 5.4 或更高';exit 1; }
  else
   case "$domain" in ''|.*|-*|*[!a-zA-Z0-9.-]*|*..*) exit 1;; esac
  fi
  alias="acme_$(printf '%s' "$domain" | sha256sum | cut -c1-24)"
  case "$4" in
   cloudflare)
    [ -f "$base/cloudflare.ini" ] && [ "$(stat -c %a "$base/cloudflare.ini")" = 600 ] && [ "$(stat -c %u "$base/cloudflare.ini")" = 0 ] || { echo '需要 root 拥有、权限 600 的 acme/cloudflare.ini'; exit 1; }
    set -- --dns-cloudflare --dns-cloudflare-credentials "$base/cloudflare.ini" --dns-cloudflare-propagation-seconds 60 --email "$3";;
   standalone|ip) set -- --standalone --email "$3";;
   *) exit 1;;
  esac
  [ "${ACME_TERMS_ACCEPTED:-}" = yes ] || { echo '请先阅读并同意证书机构服务协议'; exit 1; }
  if [ "$method" = ip ];then set -- "$@" --ip-address "$domain" --preferred-profile shortlived
  else set -- "$@" -d "$domain";fi
  cert certonly "$@" --agree-tos --cert-name "$alias" --keep-until-expiring
  schedule
  echo "证书别名 $alias"
  ;;
 renew) result=0;cert renew --quiet --no-random-sleep-on-renew || result=$?;;
 *) echo 'issue DOMAIN EMAIL cloudflare|standalone|ip 或 renew'; exit 1;;
esac
changed=0
if [ -f "$base/restart-pending" ];then changed=1;fi
for dir in "$base"/config/live/acme_*; do
 [ -f "$dir/fullchain.pem" ] || continue
 alias=${dir##*/}
 dest="certs/$alias"
 openssl x509 -in "$dir/fullchain.pem" -checkend 0 -noout >/dev/null
 if cmp -s "$dir/fullchain.pem" "$dest.crt" && cmp -s "$dir/privkey.pem" "$dest.key";then continue;fi
 openssl x509 -in "$dir/fullchain.pem" -pubkey -noout >"$base/leaf.pub"
 openssl pkey -in "$dir/privkey.pem" -passin pass: -pubout >"$base/key.pub"
 cmp -s "$base/leaf.pub" "$base/key.pub" || exit 1
 if [ -f core.json ] && grep -Fq "/$alias.crt" core.json;then touch "$base/restart-pending";changed=1;fi
 cp "$dir/fullchain.pem" "$dest.crt.next"
 cp "$dir/privkey.pem" "$dest.key.next"
 chgrp nodesubcore "$dest.crt.next" "$dest.key.next"
 chmod 640 "$dest.crt.next" "$dest.key.next"
 mv "$dest.key.next" "$dest.key"
 mv "$dest.crt.next" "$dest.crt"

done
if [ "$changed" = 1 ];then
 su -s /bin/sh -c '/opt/rust-nodesub/bin/nodesub-biao-box check -c /opt/rust-nodesub/core.json' nodesubcore
 if [ -d /run/systemd/system ];then systemctl restart nodesub-core;else rc-service nodesub-core restart;fi
 rm -f "$base/restart-pending"
fi
exit "${result:-0}"
