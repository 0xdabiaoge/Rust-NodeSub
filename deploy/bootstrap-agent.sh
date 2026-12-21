#!/bin/sh
# One-time migration for installations predating signed updates.
set -eu
umask 077
home=/opt/rust-nodesub
[ "$(id -u)" = 0 ] && [ "$#" = 2 ] || { echo '用法：sh bootstrap-agent.sh 公钥SHA256 本机架构Agent的SHA256';exit 1; }
[ ! -L /opt ] && [ ! -L "$home" ] && [ "$(stat -c %u "$home")" = 0 ] || exit 1
cd "$home"
[ "$(cat .managed)" = nodesub-v1 ] && [ ! -L bin ] && [ -x bin/nodesub-agent ] || exit 1
[ ! -e agent-key.pem ] && [ ! -L agent-key.pem ] && [ ! -e .bootstrap ] || { echo '已绑定公钥或存在未完成迁移';exit 1; }
case "$(uname -m)" in x86_64) arch=amd64;; aarch64) arch=arm64;; *) exit 1;; esac
endpoint=$(cat endpoint)
case "$endpoint" in wss://*/ws/*) ;; *) exit 1;; esac
base=${endpoint#wss://}
base=https://${base%%/ws/*}/artifact
svc(){
 if [ -d /run/systemd/system ];then systemctl "$1" nodesub-agent;else rc-service nodesub-agent "$1";fi
}
mkdir .bootstrap
restore=no
finish(){
 if [ "$restore" = yes ];then
  svc stop || :
  if [ ! .bootstrap/old -ef bin/nodesub-agent ];then mv -f .bootstrap/old bin/nodesub-agent || exit 1;fi
  rm -f agent-key.pem
  svc start || echo '旧版已恢复，请检查服务状态'
 fi
 rm -f .bootstrap-ok .bootstrap/key .bootstrap/new .bootstrap/old
 rmdir .bootstrap
}
trap finish EXIT
trap 'exit 1' HUP INT TERM
curl -fsS --max-time 30 "$base/agent-key.pem" -o .bootstrap/key
curl -fsS --max-time 180 "$base/agent-$arch" -o .bootstrap/new
[ "$(sha256sum .bootstrap/key | cut -d ' ' -f1)" = "$1" ] && [ "$(sha256sum .bootstrap/new | cut -d ' ' -f1)" = "$2" ] || { echo '请核对主控菜单 14 显示的两个摘要';exit 1; }
openssl pkey -pubin -in .bootstrap/key -noout
chmod 700 .bootstrap/new
.bootstrap/new --check-core
rm -f .bootstrap-ok
ln bin/nodesub-agent .bootstrap/old
svc stop
restore=yes
mv .bootstrap/key agent-key.pem
mv .bootstrap/new bin/nodesub-agent
svc start
n=0
while [ "$n" -lt 60 ];do
 if [ -f .bootstrap-ok ] && [ "$(cat .bootstrap-ok)" = "$2" ];then
  restore=no
  echo '已确认新版连接和配置，迁移完成'
  exit 0
 fi
 n=$((n+1));sleep 2
done
echo '未收到主控确认，恢复旧版'
exit 1
