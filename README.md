# Rust-NodeSub

面向个人及小团体的自托管节点面板。主控以 Docker Compose 部署，Agent 分别运行在 Ubuntu、Debian 或 Alpine。每个 Agent 只管理本机独立的 Biao-Box 服务。宿主机和 LXC 实例分别注册。

**状态为待 CI 的完整功能候选源码。没有完成编译、部署或真实协议验收。请仅在独立测试机验证，暂勿用于生产或导入真实用户凭据。**

## 目录

| 路径 | 内容 |
| --- | --- |
| src/lib.rs | 节点模型、协议限制、Biao-Box 服务端和客户端配置 |
| src/server.rs | Axum 主控、注册、WSS、订阅、配额、加密存储 |
| STATIC_REVIEW.md | 需求对应代码、修复范围与剩余验收条件 |
| src/catalog.rs、src/cache.rs | 外部节点目录和核心发布包缓存 |
| src/sources.rs | 外部订阅同步、域名限制和快照 |
| src/codec.rs、src/profile.rs | URI、YAML、JSON 转换，动态筛选和输出 |
| src/manage.rs、src/notify.rs | 批量操作、备份恢复、告警通知 |
| src/releases.rs、src/probe.rs | 版本切换、真实请求检查 |
| deploy/artifacts.py | 独立测试机的安装目录准备工具 |
| deploy/certificates.sh | 独立 Certbot 申请及续期 |
| OPERATIONS.md | 运行维护、恢复与升级说明 |
| src/agent.rs | Linux Agent、配置应用、回滚、gRPC 采集 |
| web/ | React + TypeScript，esbuild 打包 |
| deploy/install.sh | 被控机一次性安装脚本 |
| .github/workflows/ci.yml | CI 检查与临时测试环境 |
| .github/workflows/release.yml | 手动构建、可选 GHCR 和 GitHub Release 发布 |
| web/maintenance.tsx、src/maintenance.rs、deploy/manager.py | 主控维护、受限宿主机任务 |
| [SECURITY_REVIEW.md](SECURITY_REVIEW.md) | 本轮静态安全与业务逻辑审查 |
| ACCEPTANCE.md | CI 和测试机验收清单 |

## 中文部署菜单

在目标 Linux 服务器的完整项目目录内，以 root 运行 `sh install.sh`。这是主控菜单。deploy/install.sh 是面板为被控机提供的注册脚本，两者不能互换。

1. 选择 1 检查，再按需选择 2 安装依赖。选择 3 部署，使用已导入的可信镜像或在服务器构建。不要与下方手动部署方式混用。
2. 可选独立 Nginx 容器、原生 HTTPS IP 直连或已有 HTTPS 反代。前两种可自动向 Let’s Encrypt 申请并定时续期，也可导入受信任证书链和私钥。自动模式要求域名指向本机或使用公网 IP，且本机可临时监听公网 TCP 80。自有反代只接入回环地址。
3. 选择 10 查看管理员令牌。将 /opt/nodesub-panel/.env 单独保密备份。在面板「主控维护」准备指定架构的核心安装包。菜单 11 仅作本机文件导入的备用方式。
4. 选择 12 会永久删除该菜单部署的主控及数据。先阅读 [管理和卸载范围](OPERATIONS.md#中文主控菜单)。

## 构建与部署准备

以下步骤仅供后续授权的 CI 和独立测试环境使用。当前仓库没有附带任何核心、Agent 成品或密钥。

1. GitHub Actions 在 PR、推送 main/master 或手动触发时运行。前端先生成 web/app.js，Rust 主控把它编入程序。工作流 CI 只检查和验证。独立的「构建与发布」在同提交通过 CI 后手动运行，生成 amd64、arm64 主控镜像和双架构 musl Agent。ARM runner 的可用性取决于仓库和套餐。初次构建尚无锁文件，验证后应留存 Cargo.lock 和前端 package-lock.json。
2. 测试机准备 Docker Compose 和外部 HTTPS 反代。复制 .env.example 为 .env。PUBLIC_URL 使用不带路径的 HTTPS 源站。ADMIN_TOKEN 与 DATA_KEY 分别设置为两个不同的随机值，每个建议使用至少 32 字节随机数的十六进制编码。权限限制为仅部署用户可读。遗失 DATA_KEY 会导致原数据库无法恢复。
3. 外部订阅仅允许 HTTPS 443。SOURCE_HOSTS 用逗号列出完全匹配的可信域名，留空禁用网络拉取。禁止自动跳转，DNS 结果经筛选并固定。默认每 6 小时同步，可修改周期，节点减少超过一半时保留旧版本，等待人工接受。接受 URI、Base64、Mihomo proxies 以及 sing-box outbounds 子集。外部来源无法在第三方服务器独立停用或计量。
4. 将经核验的 Agent 和自行发布的 Biao-Box Linux **解压后二进制**放入 artifacts/。文件名为 agent-amd64、core-amd64、agent-arm64、core-arm64。只部署一种架构时可只准备对应两个文件。在该目录对实际文件执行 sha256sum，写入 SHA256SUMS，格式是校验值、两个空格、文件名。部署前对照可信发布记录独立核验原包。主控会公开提供白名单中的二进制和校验文件，禁止在此目录放置机密。文件及目录需允许容器 UID 10001 读取。
5. 在测试机项目目录执行 `docker compose up -d --build`。Compose 仅绑定回环地址 127.0.0.1:18080，持久化卷 state 保存数据库。若使用 CI 镜像包，可在测试机导入后将 nodesub:ci 标记为 rust-nodesub:local，再用 `docker compose up -d --no-build`。
6. 由现有 HTTPS 反代转发全部路径到该端口。放行 /ws/ 下的 WebSocket Upgrade，超时建议大于 120 秒。关闭订阅 URL、管理令牌、请求体等敏感数据日志。限制 /api/ 的来源与请求频率。Agent 需要可信公共 CA 和能到达主控的 IPv4 或 IPv6 路径。
7. 打开主控，输入 ADMIN_TOKEN。令牌仅保留在前端运行内存中，刷新后需要重新输入。管理员可以看到所有成员的订阅及节点链接，请勿共享管理令牌。

## 面板维护服务

主控继续以 Compose 部署。菜单 3 同时在宿主机部署 nodesub-panel-manager，它只监听本机 Unix 套接字，允许面板在自身重建期间保留任务。主控容器不持有 Docker 套接字和宿主机签名私钥。手动运行 Compose 不会自动启用面板维护能力。已由老菜单部署的实例需先使用包含维护页的新主控和新部署文件，菜单 5 仅修复宿主机服务及控制目录挂载，不更新主控镜像。

## 联动更新

进入「主控维护」更新主控。健康检查成功后发布签名清单。已支持自更新的 Agent 按实际文件差异升级，离线机器重连后补齐。成功后清除托管旧版和临时备份，面板的「同步镜像内 Agent」用于重发。升级前备份数据、密钥及历史发行包。详见 [联动升级和旧机引导](OPERATIONS.md#主控和-agent-联动升级)。

## 被控机

新安装在被控机保存 certificates.sh 和 retire.sh。执行 `sh /opt/rust-nodesub/retire.sh` 可选归档或永久删除。证书命令、专用账号及卸载保护详见 [运行维护](OPERATIONS.md#被控机永久卸载)。

在“服务器”添加服务器、发布地址、端口池和统计端口。默认统计端口 0，适用于缺少 with_v2ray_api 的 Biao-Box v1.0.1。需要计量时先确认替换版本启用了该标签，再选择未占用的本机端口。不要对外转发 gRPC 接口。

生成的注册命令含一次性凭据，30 分钟内有效。仅在本人授权的全新测试实例中使用，注意终端历史和剪贴板。安装脚本要求 root、curl、CA 证书、sha256sum、awk、sed、openssl、系统用户及服务管理工具。它不会安装系统包，不会改动 NAT、DNS、防火墙或其他代理服务。校验文件与二进制来自同一主控，无法抵御主控本身被篡改。安装前审阅脚本并验证来源。

- 专用目录为 /opt/rust-nodesub，服务为 nodesub-agent、nodesub-core。Agent 以 root 管理这两个专用配置及服务，核心使用 nodesubcore 账户。现有安装目录和同名服务会阻止重复安装。注册后中途失败应先核实残留再处理，完整安装可用 deploy/retire.sh --archive 停用并归档专用服务，保留系统账户和数据。
- 证书可以从主控导入 PEM 链和私钥，也可在被控机 certs/ 内预置 别名.crt 与 别名.key。别名仅用字母、数字、下划线和短横线。确保 nodesubcore 能读取，建议 root:nodesubcore 0640。Agent 通过 openssl 检查域名和到期日。上传证书会经过主控并加密保存在其数据库，私钥优先选择本机预置。更新已有文件后需在面板重试下发。
- 创建成员，再创建入站，选择默认成员。监听端口 0 从配置池中随机选择，也可指定池内端口。范围映射如 20000-20009=30000-30009，创建和改端口时生效，已有入站不会批量改写。设置端口映射不会真实创建 NAT 规则。实际占用、LXC 权限和公网可达性由测试机验收。
- 每个独立凭据对应一个稳定统计标识。SS 当前为 aes-256-gcm 单用户，不提供独立用户名计量。其他协议需逐一验证。TUIC 使用独立生成的 UUID 和密码。
- 直连、HTTP、HTTPS、SOCKS 出站可按入站选择。Agent 先检查候选配置，保存上个版本，再重启服务并检查进程。启动失败尝试恢复。相同失败版本约两分钟后重试，也可在修复后点“重试”。服务重启会中断活动连接，进程存在也不能证明真实协议已通。
- 凭据及关联入站和出口匹配已应用回执后才会加入订阅。撤销 Agent 仅取消控制连接，远端服务会继续运行。停用成员或凭据需等待 Agent 成功应用。更换订阅地址无法撤销已经导出的独立凭据。

## 订阅和用量

成员页提供 Base64、URI、Mihomo、Biao-Box 和官方 sing-box 地址。Mihomo 返回 JSON 形式的 YAML 兼容对象。Biao-Box / sing-box 返回 outbounds 片段，需合并到客户端配置。官方 sing-box 目标遇到 XHTTP 会拒绝输出。混合订阅通过统一转换器生成，支持范围见 OPERATIONS.md。未匹配目标或无法表达的混合配置会返回错误。

Agent 约每 15 秒读取累计计数，按核心进程代次计算差值，本地账本 ledger.json 保存累计量。主控记录每个凭据方向的最大已收值，避免重复上报。不可随意删除账本，账本标识变化需重新绑定，丢失的未上报流量无法恢复。主控配额按上传下载合计计算，周期按 UTC 月份。跨服务器额度、到期和停用依赖主控与 Agent 在线同步，独立额度和到期时间可通过最后一次下发的策略离线检查，共享额度无法跨机器实时核算。核心突然退出可能损失最后一次采样窗口。关停计量或不支持用户身份的协议无法执行可靠的流量限制。

主控使用 SQLite WAL 和 AES-GCM 加密单条状态快照，适用于首版小规模试用，写放大和高频上报需压测。备份前停止主控并完整保存 state 卷，另行安全保存 DATA_KEY。Agent 配置和账本位于被控机，必须分别备份。主控数据卷直接回滚前需要核对身份和累计量。

## 扩展管理

详见 [运行维护](OPERATIONS.md)。额外订阅可复用处理方案，添加标签、规则和代理组。配置变更前备份，先用一个隔离实例验证。对外通知、ACME 和主动检查默认均关闭。

## 验证边界

所有功能处于待 CI 和部署验收状态。首次 CI 会输出依赖锁文件，尚未将实际锁定版本提交到项目。主控和 Agent 的 AMD64、ARM64 工作流均未运行。首版使用单管理员令牌，分享成员仅持有订阅。暂未指定项目开源许可证，不包含 Biao-Box 二进制。
