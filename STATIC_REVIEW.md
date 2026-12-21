# Rust-NodeSub 静态审查与验收边界

本次按已确认需求检查代码和部署文件。以下列出实现位置和后续应观察到的结果。未运行编译器、脚本、测试、容器或真实核心。所有项目均待 CI 或独立测试机验证。

| 需求 | 实现位置 | 验收重点 |
| --- | --- | --- |
| 单主控、个人和小团体 | compose、Dockerfile、src/server.rs、src/manage.rs | HTTPS 反代、管理令牌、SQLite 加密状态、备份密钥不匹配时拒绝恢复，恢复后重新绑定 |
| 每台虚机或实例独立安装 | deploy/install.sh、rebind.sh、retire.sh | Ubuntu、Debian 的 systemd 和 Alpine 的 OpenRC，AMD64 与 ARM64，重复安装应停止，安装前后其他核心的服务、配置和进程不变 |
| 单核心多入站、多用户 | src/lib.rs、src/agent.rs | 逐协议验证客户端连接、独立凭据和停用。SS 的 aes-256-gcm 使用单用户独立入站。宿主机 Agent 不枚举或管理 LXC |
| 端口和地址 | src/server.rs 的 allocate、src/agent.rs 的 listeners | IPv4、IPv6、双栈、随机和指定端口、范围映射、冲突及并发争抢。映射只影响发布地址，防火墙和 NAT 由管理员维护 |
| TLS 和 Reality | src/lib.rs、src/manage.rs、deploy/certificates.sh | 测试自签证书信任、PEM 导入、本机证书引用、域名失配、过期、续期后重载。ACME 在被控机配置，DNS 密钥不进入主控 |
| 发布与恢复 | src/agent.rs、src/releases.rs、src/cache.rs | 核心低权限预检、应用回执、重试、配置和版本回滚、更新中断后重启、缓存摘要错误。升级前独立保存主控卷和被控机账本 |
| 流量与限额 | src/agent.rs 的 Ledger、src/server.rs 的 report 与 roll、src/lib.rs 的 restricted | 两个用户分别传输，核对上下行、重复上报、进程重启、账本重建、月界与离线恢复。统计端口为 0 时不计量 |
| 节点库与外部来源 | src/sources.rs、src/catalog.rs、web/catalog.tsx | 同一节点出现在多个来源，核对来源关系、按节点选择、批量隐藏、标签、来源编辑与同步竞争、骤减确认和回退 |
| 混合订阅与转换 | src/profile.rs、src/codec.rs、web/operations.tsx | 成员与分享链接各自轮换、独立规则、多次排序、过滤结果、重名、无可用节点、目标不支持的扩展。导入真实目标客户端确认 |
| 监测与告警 | src/probe.rs、src/notify.rs | 本机监听、主动请求和真实公网可达性分别判断。探测进程不可被识别为主核心。关闭探测后核对进程退出 |
| 交付 | .github/workflows/ci.yml、deploy/smoke.py、web/ci-browser.mjs | GitHub 上构建、单测、主控容器和浏览器检查、模拟 Agent 的 WebSocket 回执与重复计数、两架构产物。首轮提取锁文件再纳入版本管理 |

## 故障场景

- 先维持可用入站，再增加配置错误的第二个入站。原凭据仍可用，新凭据不应在回执前发布。轮换凭据后，旧凭据在远端应用前仍可能有效。排除端口冲突后等待约两分钟或手工重试。
- 核心启动、配置替换和版本升级过程中分别模拟服务中断。核对实际运行版本、配置摘要、最近一次成功策略和流量账本。若恢复标记损坏，保留现场，勿手工清空账本。
- 主控断联约 90 秒后检查最近成功下发的本机策略。跨机共享配额在离线时无法精确合并。离线不自行重置月额度，跨月延迟上报可能计入新周期。撤销绑定不会主动卸载远端核心。
- 主控默认不授低端口能力。systemd 安装时只有显式传入 NODESUB_LOW_PORTS=1 才给专用核心授予绑定低端口的能力。OpenRC 按系统自身权限处理。最近的端口占用报告存在延迟。
- 管理状态刷新不应返回完整订阅链接、授权密钥、来源 URL、PEM 私钥或历史配置。主动展示的安装命令含一次性票据，注意终端历史、剪贴板和反代日志。

## 需要真实环境确认的依赖

- 使用自维护 Biao-Box。若版本输出不含 with_v2ray_api，开启统计的计划会被拒绝。需使用带标签的发行包并实测用户和单用户入站计数。本项目未修改上游核心。
- 官方 sing-box 目标遇到 XHTTP 将拒绝转换。Biao-Box 与 Mihomo 的组合需按客户端版本验证。第三方订阅仅处理已实现字段，外部凭据的直接使用量和撤销权限由上游控制。
- 主控每次持久化均加密整个状态，面向小规模部署。大批外部节点或频繁心跳会增加写入成本。正式使用前应观察数据库增长、内存、同步耗时和备份恢复时长。
- 现有 WebSocket 冒烟用例在 CI 内部回环地址模拟 Agent，不覆盖 WSS 反代、系统服务、真实 gRPC 或端到端流量。后续按 ACCEPTANCE.md 逐项记录实测证据。
