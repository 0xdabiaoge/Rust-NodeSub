#!/bin/sh
# Only a disposable container, no bind mounts, network or Docker socket.
set -eu
[ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] || exit 1
docker run --rm --network none -i alpine:3.22 sh -eu -c '
 cat >/retire.sh
 home=/opt/rust-nodesub
 mkdir -p "$home" /etc/init.d /etc/periodic/hourly
 addgroup -S nodesubcore
 adduser -S -D -H -s /sbin/nologin -G nodesubcore nodesubcore
 echo nodesub-v1 >"$home/.managed"
 echo "$(id -u nodesubcore):$(id -g nodesubcore)" >"$home/.account"
 echo "# nodesub-agent-acme-v1" >/etc/periodic/hourly/nodesub-agent-acme
 echo untouched >/etc/init.d/sing-box
 echo "$home/bin/nodesub-agent" >/etc/init.d/nodesub-agent
 echo "$home/bin/nodesub-biao-box" >/etc/init.d/nodesub-core
 printf "#!/bin/sh\nexit 3\n" >/usr/bin/rc-service
 chmod +x /usr/bin/rc-service
 if echo cancel | sh /retire.sh --purge;then exit 1;fi
 test -f "$home/.managed"
 echo "DELETE nodesub-agent" | sh /retire.sh --purge
 test ! -e "$home"
 test ! -e /etc/init.d/nodesub-agent
 test ! -e /etc/init.d/nodesub-core
 test ! -e /etc/periodic/hourly/nodesub-agent-acme
 test "$(cat /etc/init.d/sing-box)" = untouched
 if id nodesubcore 2>/dev/null;then exit 1;fi
' <deploy/retire.sh
