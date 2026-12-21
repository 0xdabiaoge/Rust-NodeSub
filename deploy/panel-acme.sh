#!/bin/sh
# 由主控管理脚本加载，共用实例锁、Compose 和健康检查。
acme_unit=nodesub-panel-acme
acme_job=/etc/periodic/hourly/nodesub-panel-acme
acme_image=certbot/certbot:v5.4.0
timer_files(){
 if [ "$ID" = alpine ];then
  echo "$acme_job"
 else
  printf '/etc/systemd/system/%s.%s\n' "$acme_unit" service "$acme_unit" timer
 fi
}
check_timer(){
 for path in $(timer_files);do
  [ ! -L "$path" ] || die "续期文件为链接，拒绝操作 $path"
  if [ -e "$path" ];then
   [ -f "$path" ] && grep -Fxq '# nodesub-panel-acme-v1' "$path" || die "文件归属不明 $path"
  elif [ "$ID" != alpine ] && systemctl cat "${path##*/}" >/dev/null 2>&1;then
   die "已有同名系统服务 $path"
  fi
 done
}
timer_on(){
 check_timer
 if [ "$ID" = alpine ];then
  mkdir -p /etc/periodic/hourly
  grep -Eq '^[^#].*run-parts[[:space:]]+/etc/periodic/hourly' /etc/crontabs/root || die '请恢复 Alpine 默认 hourly 定时任务'
  cat >"$acme_job" <<'EOF'
#!/bin/sh
# nodesub-panel-acme-v1
case "$(date +%H)" in 00|06|12|18) exec /bin/sh /opt/nodesub-panel/install.sh --action renew;; esac
EOF
  chmod 700 "$acme_job"
  rc-update add crond default
  rc-service crond status >/dev/null 2>&1 || rc-service crond start
 else
  cat >"/etc/systemd/system/$acme_unit.service" <<'EOF'
# nodesub-panel-acme-v1
[Unit]
Description=Renew Rust-NodeSub panel certificate
After=network-online.target docker.service
[Service]
Type=oneshot
TimeoutStartSec=20min
ExecStart=/bin/sh /opt/nodesub-panel/install.sh --action renew
EOF
  cat >"/etc/systemd/system/$acme_unit.timer" <<'EOF'
# nodesub-panel-acme-v1
[Unit]
Description=Check Rust-NodeSub panel certificate every six hours
[Timer]
OnCalendar=*-*-* 00,06,12,18:00:00
RandomizedDelaySec=10min
Persistent=true
[Install]
WantedBy=timers.target
EOF
  systemctl daemon-reload
  systemctl enable --now "$acme_unit.timer"
 fi
}
timer_off(){
 if [ ! -f "$root/acme-managed" ];then return;fi
 check_timer
 if [ "$ID" != alpine ] && [ -f "/etc/systemd/system/$acme_unit.timer" ];then
  systemctl disable --now "$acme_unit.timer"
 fi
 for path in $(timer_files);do rm -f "$path";done
 if [ "$ID" != alpine ];then systemctl daemon-reload;fi
 rm -f "$root/acme-managed"
}
bot(){
 docker run --rm --network host -v "$root/acme:/etc/letsencrypt" "$acme_image" "$@" --non-interactive
}
issue(){
 [ "$port" != 80 ] || die '自动签发需要保留 TCP 80'
 if [ "$mode" = 2 ];then
  python3 - "$host" <<'PY'
import ipaddress,sys
ip=ipaddress.ip_address(sys.argv[1])
if not ip.is_global or ip.is_multicast or ip.is_reserved:
    sys.exit("自动签发要求公网单播 IP")
PY
  set -- --ip-address "$host" --preferred-profile shortlived
 else
  set -- -d "$host"
 fi
 check_timer
 echo '域名须解析到本机，公网 TCP 80 须可达且可临时绑定。将向 Let’s Encrypt 提交标识和邮箱，证书记录公开。'
 ask '证书通知邮箱：'; mail=$reply
 case "$mail" in ?*@?*.?*) ;; *) die '邮箱格式不正确';; esac
 agree '是否同意 https://letsencrypt.org/repository/ 中的订户协议，并启用本机定时续期？'
 mkdir -p "$root/acme" "$root/deploy"
 cp "$src/install.sh" "$root/install.sh.next"
 mv "$root/install.sh.next" "$root/install.sh"
 cp "$src/deploy/panel-acme.sh" "$root/deploy/panel-acme.sh.next"
 mv "$root/deploy/panel-acme.sh.next" "$root/deploy/panel-acme.sh"
 lineage=$(printf '%s' "$host" | sha256sum | cut -c1-32)
 bot certonly --standalone --preferred-challenges http --cert-name "$lineage" --keep-until-expiring --agree-tos --email "$mail" "$@"
 cert=$root/acme/live/$lineage/fullchain.pem
 key=$root/acme/live/$lineage/privkey.pem
 printf '%s\n' "$lineage" >"$stage/tls/auto"

}
read_entry(){
 port=$(sed -n 's/^PANEL_PORT=//p' "$root/.env")
 url=$(sed -n 's/^PUBLIC_URL=//p' "$root/.env")
 host=$(python3 -c 'import sys,urllib.parse;print(urllib.parse.urlsplit(sys.argv[1]).hostname)' "$url")
 if grep -q NODESUB_TLS "$root/entry.yaml";then mode=2
 elif grep -q 'nginx:' "$root/entry.yaml";then mode=1
 else mode=3;fi
}
recreate_entry(){
 if [ "$mode" = 1 ];then dc up -d --no-build --no-deps --force-recreate nginx
 else dc up -d --no-build --force-recreate nodesub;fi
}
renew_panel(){
 owned
 [ -f "$root/tls/auto" ] || { echo '当前入口未启用自动续期';return; }
 ready;read_entry
 lineage=$(cat "$root/tls/auto")
 [ "$lineage" = "$(printf '%s' "$host" | sha256sum | cut -c1-32)" ] || die '证书与当前入口不匹配'
 bot renew --cert-name "$lineage" --no-random-sleep-on-renew
 cert=$root/acme/live/$lineage/fullchain.pem
 key=$root/acme/live/$lineage/privkey.pem
 if cmp -s "$cert" "$root/tls/fullchain.pem" && cmp -s "$key" "$root/tls/privkey.pem";then
  openssl x509 -in "$cert" -noout -enddate -checkend 21600
  return
 fi
 if ! dc ps --status running --services | grep -qx nodesub;then
  echo '主控未运行，保留已续签证书，启动时再安装';return
 fi
 stage=$(mktemp -d "$root/.renew.XXXXXXXX")
 trap 'rm -rf -- "$stage"' EXIT
 mkdir -m 755 "$stage/tls"
 cp "$root/tls/auto" "$stage/tls/"
 prepare_tls
 mv "$root/tls" "$root/tls.previous"
 mv "$stage/tls" "$root/tls"
 if recreate_entry && healthy;then
  rm -rf -- "$root/tls.previous"
  echo '新证书已部署'
 else
  mv "$root/tls" "$stage/failed"
  mv "$root/tls.previous" "$root/tls"
  recreate_entry
  die '新证书部署失败，已恢复旧文件，下次任务将重试'
 fi
}
