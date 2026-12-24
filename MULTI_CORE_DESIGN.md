# 多核心 / 端口转发 / 链式中转 设计

## 核心最新稳定版（2026-12-25 核实，排除 prerelease）

| 核心 | 仓库 | 版本 | amd64 摘要 | arm64 摘要 |
|------|------|------|------------|------------|
| sing-box 官方 | SagerNet/sing-box | v1.14.11 | 4ee312005becc6cdb9315508f42238d2908eac62cde895d2000aa278ec7feeec | ec4d676f4f92b6f75065eb9b8e5ea9a3f4181d0624ba1517b5bebd4409bf4182 |
| Xray 官方 | XTLS/Xray-core | v26.12.22 | 70d9c5eaee8950b117c1a00ee118ae1e65d3bfd4217c7447a4b37b0cb9d7d34e (Xray-linux-64.zip) | 8285bb6947cd549abdee391ec022860bdf1230a410b4fc57bd2ecbedbe9c4bd6 (Xray-linux-arm64-v8a.zip) |
| Biao-Box | 0xdabiaoge/sblite-core | v1.0.1 | 8808e43c864e6d5b89e4c57b1c350818f8c01f729b68d7b405be756690e87777 | 3d14c642e8d8e98cba6b9c93df20675350d3480687b67431fa49dae8f1404b55 |

## 支持矩阵（协议 × 传输 × 安全）

图例：✓ 支持；— 不适用；✗ 不支持

### Biao-Box (sblite-core / sing-box 系)

| 协议 | tcp | ws | http | httpupgrade | grpc | quic | xhttp | tls | reality | none |
|------|-----|----|------|-------------|------|------|-------|-----|---------|------|
| shadowsocks | ✓ | — | — | — | — | — | — | — | — | ✓ |
| vmess | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ |
| vless | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓(非 ws) | ✗ |
| trojan | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗ |
| hysteria2 | ✓(QUIC) | — | — | — | — | — | — | ✓ | ✗ | ✗ |
| tuic | ✓(QUIC) | — | — | — | — | — | — | ✓ | ✗ | ✗ |
| anytls | ✓ | — | — | — | — | — | — | ✓ | ✗ | ✗ |
| forward | ✓ | — | — | — | — | — | — | — | — | ✓ |

### sing-box 官方 v1.14

同 Biao-Box，但 **xhttp 不支持**；另支持 hysteria(v1)、naive（面板可选）。grpc 在官方默认构建中可用（probe 通过）。

### Xray v26.12.22

| 协议 | tcp | ws | httpupgrade | grpc | kcp | xhttp/splithttp | tls | reality | none |
|------|-----|----|-------------|------|-----|-----------------|-----|---------|------|
| shadowsocks | ✓ | — | — | — | — | — | — | — | ✓ |
| vmess | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✓ |
| vless | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| trojan | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ | ✗ | ✗* |
| forward (dokodemo-door) | ✓ | — | — | — | — | — | — | — | ✓ |

\* Trojan 通常要求 TLS。旧 http 传输已移除。ws/grpc/httpupgrade 仍可用但官方标记 deprecated，面板仍提供。

Xray 不支持：hysteria2、tuic、anytls、naive（这些仅 sing-box 系）。

## 端口转发

- 入站 kind=`forward`
- sing-box / Biao-Box：`direct` inbound + override_address/port + network
- Xray：`dokodemo-door`
- 字段：listen、port、forward_host、forward_port、network(tcp|udp|空=双栈)

## 链式中转

- 已有：入站绑定 exit；exit.kind=pool 为 urltest
- 新增：exit.kind=`chain`，children 顺序为跳板，sing-box 用 detour，Xray 用 dialerProxy
- 订阅：链式对客户端仍表现为入口节点 URI（中转在服务端完成）

## 域名

选用 `nodesub.xiaochou.ddns-ip.net` → 186.244.245.58（DNS only）。区目前 0 条记录，需父代理创建 A 记录。
