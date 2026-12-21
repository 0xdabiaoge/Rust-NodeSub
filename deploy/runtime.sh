docker_local(){
 [ "$(docker context show)" = default ] || die '拒绝操作非默认 Docker 上下文'
 docker info >/dev/null || die 'Docker 服务不可用'
 docker compose version >/dev/null || die '缺少 Docker Compose 插件'
}
owned(){
 [ -d "$root" ] && [ "$(stat -c %u:%a "$root")" = 0:700 ] &&
 [ ! -L "$root/.owner" ] && [ "$(cat "$root/.owner")" = nodesub-panel-v1 ] || die '没有找到本脚本管理的主控，或目录权限异常'
}
dc(){
 (cd "$root" || exit 1
 set -- -p "$project" --env-file .env -f compose.yaml -f entry.yaml "$@"
 docker compose "$@")
}
ready(){
 owned
 [ -f "$root/entry.yaml" ] && [ -f "$root/.env" ] || die '尚未配置访问入口'
 docker_local
}
healthy(){
 n=0
 while [ "$n" -lt 25 ];do
  if [ "$mode" = 3 ];then
   result=$(curl --noproxy '*' -fsS --max-time 3 http://127.0.0.1:18080/health 2>/dev/null) || result=''
  else
   result=$(curl --noproxy '*' -fsS --max-time 3 --connect-to "::127.0.0.1:$port" "$url/health" 2>/dev/null) || result=''
  fi
  [ "$result" != ok ] || return 0
  n=$((n+1));sleep 2
 done
 echo '本机健康检查失败，请核对端口、证书及容器日志。' >&2
 dc ps >&2
 return 1
}
. "$src/deploy/panel-acme.sh"
prepare_tls(){
  [ -f "$cert" ] && [ -f "$key" ] || die '证书或私钥文件不存在'
  cp -- "$cert" "$stage/tls/fullchain.pem"
  cp -- "$key" "$stage/tls/privkey.pem"
  cert=$stage/tls/fullchain.pem; key=$stage/tls/privkey.pem
  check=-verify_hostname
  [ "$mode" != 2 ] || check=-verify_ip
  openssl verify -purpose sslserver "$check" "$host" -untrusted "$cert" "$cert" || die '证书链、有效期或名称校验失败'
  openssl x509 -in "$cert" -noout -pubkey >"$stage/a"
  openssl pkey -passin pass: -in "$key" -pubout >"$stage/b"
  [ "$(cat "$stage/a")" = "$(cat "$stage/b")" ] || die '证书与私钥不匹配'
  chmod 644 "$cert";chmod 600 "$key"
  if [ "$mode" = 2 ];then chown 10001:10001 "$key";fi
}
publish_agents(){
 container=$(dc ps -q nodesub) || return 1
 [ -n "$container" ] || return 1
 python3 -I "$src/deploy/publish.py" image "$container" || return 1
}
finish_update(){
 publish_agents || die '主控已启动，Agent 发布未完成。保留回退标签，修复后用面板同步操作 重试'
 if [ -f "$root/.previous" ];then
  prior=$(cat "$root/.previous")
  if docker image inspect rust-nodesub:managed-previous >/dev/null 2>&1;then
   [ "$prior" = "$(docker image inspect -f '{{.Id}}' rust-nodesub:managed-previous)" ] || die '回退标签归属不符'
   docker image rm rust-nodesub:managed-previous
  fi
  rm -f "$root/.previous"
 fi
 # Remove only an unreferenced image that was recorded as the previous controller.
 if [ -f "$root/.old-image" ];then
  old=$(cat "$root/.old-image")
  if docker image inspect "$old" >/dev/null 2>&1 &&
     [ "$(docker image inspect --format '{{len .RepoTags}}' "$old")" = 0 ] &&
     [ -z "$(docker ps -aq --filter "ancestor=$old")" ];then
   docker image rm "$old" || echo '旧镜像仍被依赖，保留'
  fi
  rm -f "$root/.old-image"
 fi
}
