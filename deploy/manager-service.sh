#!/bin/sh
manager_unit(){
 if [ "$ID" = alpine ];then unit=/etc/init.d/nodesub-panel-manager
 else unit=/etc/systemd/system/nodesub-panel-manager.service;fi
 [ ! -L "$unit" ] || die '维护服务路径异常'
 if [ -e "$unit" ];then
  grep -Fxq '# nodesub-panel-manager-v1' "$unit" || die '已有同名服务，拒绝覆盖'
 elif [ "$ID" != alpine ] && systemctl cat nodesub-panel-manager.service >/dev/null 2>&1;then
  die '系统已有同名服务'
 fi
}
manager_install(){
 owned
 manager_unit
 mkdir -p "$root/control" "$root/deploy"
 chmod 755 "$root/control"
 for file in install.sh deploy/manager.py deploy/runtime.sh deploy/manager-service.sh deploy/maintenance.sh deploy/panel-acme.sh deploy/artifacts.py deploy/publish.py deploy/panel-ip.yaml deploy/panel-nginx.yaml;do
  cp "$src/$file" "$root/$file.next"
  chmod 600 "$root/$file.next"
  mv "$root/$file.next" "$root/$file"
 done
 if [ ! -f "$root/registry" ];then
  repo=$(docker image inspect -f '{{ index .Config.Labels "org.nodesub.repository" }}' "$image" 2>/dev/null || :)
  if printf '%s\n' "$repo" | grep -Eq '^[a-z0-9-]+/[a-z0-9._-]+$';then
   printf '%s\n' "$repo" >"$root/registry"
   echo "已绑定初装镜像发行仓库 ghcr.io/$repo"
  fi
 fi
 if [ "$ID" = alpine ];then
  cat >"$unit" <<'EOF'
#!/sbin/openrc-run
# nodesub-panel-manager-v1
command=/usr/bin/python3
command_args="-I /opt/nodesub-panel/deploy/manager.py"
supervisor=supervise-daemon
respawn_delay=8
depend() { need docker; }
EOF
  chmod 755 "$unit"
  rc-update add nodesub-panel-manager default
  rc-service nodesub-panel-manager restart
 else
  cat >"$unit" <<'EOF'
# nodesub-panel-manager-v1
[Unit]
Description=NodeSub local maintenance
After=docker.service
[Service]
ExecStart=/usr/bin/python3 -I /opt/nodesub-panel/deploy/manager.py
Restart=on-failure
RestartSec=5
NoNewPrivileges=yes
PrivateTmp=yes
UMask=0077
[Install]
WantedBy=multi-user.target
EOF
  chmod 644 "$unit"
  systemctl daemon-reload
  systemctl enable nodesub-panel-manager.service
  systemctl restart nodesub-panel-manager.service
 fi
 tries=0
 while [ ! -S "$root/control/manager.sock" ];do
  tries=$((tries+1));[ "$tries" -lt 20 ] || die '未找到维护服务套接字，请检查服务日志'
  sleep 1
 done
}
manager_remove(){
 manager_unit
 [ -f "$unit" ] || return 0
 if [ "$ID" = alpine ];then
  if rc-service nodesub-panel-manager status >/dev/null 2>&1;then rc-service nodesub-panel-manager stop;fi
  rc-update del nodesub-panel-manager default
 else systemctl disable --now nodesub-panel-manager.service;fi
 rm -f "$unit"
 if [ "$ID" != alpine ];then systemctl daemon-reload;fi
}
