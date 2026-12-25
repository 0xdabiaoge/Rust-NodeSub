//! Multi-core catalog: kinds, releases, protocol matrices, and config adapters.
use anyhow::{bail, ensure, Result};
use serde_json::{json, Value};
use super::{Inbound, Account, Exit, Plan, parts, valid_host};

pub const CORE_BIAO: &str = "biao-box";
pub const CORE_SING: &str = "sing-box";
pub const CORE_XRAY: &str = "xray";

pub fn valid_core(core: &str) -> bool {
    matches!(core, CORE_BIAO | CORE_SING | CORE_XRAY)
}

pub fn default_release(core: &str) -> &'static str {
    match core {
        CORE_SING => "v1.14.11",
        CORE_XRAY => "v26.12.22",
        _ => "v1.0.1",
    }
}

pub fn binary_name(core: &str) -> &'static str {
    match core {
        CORE_SING => "nodesub-sing-box",
        CORE_XRAY => "nodesub-xray",
        _ => "nodesub-biao-box",
    }
}

pub fn binary_path(core: &str) -> String {
    format!("/opt/rust-nodesub/bin/{}", binary_name(core))
}

/// Asset name on GitHub Releases for a core/arch pair.
pub fn release_asset(core: &str, arch: &str) -> Result<&'static str> {
    ensure!(matches!(arch, "amd64" | "arm64"), "架构无效");
    Ok(match (core, arch) {
        (CORE_BIAO, "amd64") => "biao-box-linux-amd64.tar.gz",
        (CORE_BIAO, "arm64") => "biao-box-linux-arm64.tar.gz",
        (CORE_SING, "amd64") => "sing-box-1.14.11-linux-amd64.tar.gz",
        (CORE_SING, "arm64") => "sing-box-1.14.11-linux-arm64.tar.gz",
        (CORE_XRAY, "amd64") => "Xray-linux-64.zip",
        (CORE_XRAY, "arm64") => "Xray-linux-arm64-v8a.zip",
        _ => bail!("不支持的核心或架构"),
    })
}

pub fn release_repo(core: &str) -> Result<(&'static str, &'static str)> {
    Ok(match core {
        CORE_BIAO => ("0xdabiaoge", "sblite-core"),
        CORE_SING => ("SagerNet", "sing-box"),
        CORE_XRAY => ("XTLS", "Xray-core"),
        _ => bail!("未知核心"),
    })
}

/// Known-good SHA-256 for pinned stable assets (verified 2026-12-25).
pub fn pinned_digest(core: &str, arch: &str) -> Option<&'static str> {
    match (core, arch) {
        (CORE_BIAO, "amd64") => Some("8808e43c864e6d5b89e4c57b1c350818f8c01f729b68d7b405be756690e87777"),
        (CORE_BIAO, "arm64") => Some("3d14c642e8d8e98cba6b9c93df20675350d3480687b67431fa49dae8f1404b55"),
        (CORE_SING, "amd64") => Some("4ee312005becc6cdb9315508f42238d2908eac62cde895d2000aa278ec7feeec"),
        (CORE_SING, "arm64") => Some("ec4d676f4f92b6f75065eb9b8e5ea9a3f4181d0624ba1517b5bebd4409bf4182"),
        (CORE_XRAY, "amd64") => Some("70d9c5eaee8950b117c1a00ee118ae1e65d3bfd4217c7447a4b37b0cb9d7d34e"),
        (CORE_XRAY, "arm64") => Some("8285bb6947cd549abdee391ec022860bdf1230a410b4fc57bd2ecbedbe9c4bd6"),
        _ => None,
    }
}

pub fn cache_filename(core: &str, tag: &str, arch: &str) -> Result<String> {
    ensure!(super::valid_tag(tag) || (core == CORE_XRAY && tag.starts_with('v')), "版本无效");
    ensure!(matches!(arch, "amd64" | "arm64"), "架构无效");
    Ok(format!("{core}-{tag}-{arch}.binpkg"))
}

#[derive(Clone, Debug)]
pub struct Combo {
    pub protocol: &'static str,
    pub transports: &'static [&'static str], // "" = plain/tcp
    pub securities: &'static [&'static str],
}

pub fn matrix(core: &str) -> &'static [Combo] {
    match core {
        CORE_XRAY => &XRAY_MATRIX,
        CORE_SING => &SING_MATRIX,
        _ => &BIAO_MATRIX,
    }
}

pub fn protocols(core: &str) -> Vec<&'static str> {
    matrix(core).iter().map(|c| c.protocol).collect()
}

pub fn transports_for(core: &str, protocol: &str) -> Vec<&'static str> {
    matrix(core)
        .iter()
        .find(|c| c.protocol == protocol)
        .map(|c| c.transports.to_vec())
        .unwrap_or_default()
}

pub fn securities_for(core: &str, protocol: &str) -> Vec<&'static str> {
    matrix(core)
        .iter()
        .find(|c| c.protocol == protocol)
        .map(|c| c.securities.to_vec())
        .unwrap_or_default()
}

fn grpc_service_name(path: &str) -> &str {
    path.trim_start_matches('/')
}

/// Reality transport limits by core.
/// Xray: RAW/TCP, gRPC, XHTTP only (core error otherwise).
/// sing-box / Biao-Box: no WebSocket; QUIC TLS only supports ECH, not Reality.
pub fn reality_transport_ok(core: &str, transport: &str) -> bool {
    if core == CORE_XRAY {
        matches!(transport, "" | "grpc" | "xhttp")
    } else {
        !matches!(transport, "ws" | "quic")
    }
}

pub fn supports(core: &str, protocol: &str, transport: &str, security: &str) -> bool {
    matrix(core).iter().any(|c| {
        c.protocol == protocol
            && c.transports.contains(&transport)
            && c.securities.contains(&security)
            && (security != "reality" || reality_transport_ok(core, transport))
    })
}

const TCP: &[&str] = &[""];
const SB_TR: &[&str] = &["", "ws", "http", "httpupgrade", "grpc", "quic"];
const BIAO_TR: &[&str] = &["", "ws", "http", "httpupgrade", "grpc", "quic", "xhttp"];
const XR_TR: &[&str] = &["", "ws", "httpupgrade", "grpc", "kcp", "xhttp"];
const TLS_ONLY: &[&str] = &["tls"];
const TLS_REALITY: &[&str] = &["tls", "reality"];
const NONE_ONLY: &[&str] = &[""];
const XR_VMESS_SEC: &[&str] = &["", "tls"];
const XR_VLESS_SEC: &[&str] = &["", "tls", "reality"];

static BIAO_MATRIX: [Combo; 8] = [
    Combo { protocol: "shadowsocks", transports: TCP, securities: NONE_ONLY },
    Combo { protocol: "vmess", transports: BIAO_TR, securities: TLS_ONLY },
    Combo { protocol: "vless", transports: BIAO_TR, securities: TLS_REALITY },
    Combo { protocol: "trojan", transports: BIAO_TR, securities: TLS_ONLY },
    Combo { protocol: "hysteria2", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "tuic", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "anytls", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "forward", transports: TCP, securities: NONE_ONLY },
];

static SING_MATRIX: [Combo; 10] = [
    Combo { protocol: "shadowsocks", transports: TCP, securities: NONE_ONLY },
    Combo { protocol: "vmess", transports: SB_TR, securities: TLS_ONLY },
    Combo { protocol: "vless", transports: SB_TR, securities: TLS_REALITY },
    Combo { protocol: "trojan", transports: SB_TR, securities: TLS_ONLY },
    Combo { protocol: "hysteria2", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "tuic", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "anytls", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "hysteria", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "naive", transports: TCP, securities: TLS_ONLY },
    Combo { protocol: "forward", transports: TCP, securities: NONE_ONLY },
];

static XRAY_MATRIX: [Combo; 5] = [
    Combo { protocol: "shadowsocks", transports: TCP, securities: NONE_ONLY },
    Combo { protocol: "vmess", transports: XR_TR, securities: XR_VMESS_SEC },
    Combo { protocol: "vless", transports: XR_TR, securities: XR_VLESS_SEC },
    Combo { protocol: "trojan", transports: XR_TR, securities: TLS_ONLY },
    Combo { protocol: "forward", transports: TCP, securities: NONE_ONLY },
];

pub fn validate_inbound(core: &str, i: &Inbound) -> Result<()> {
    ensure!(valid_core(core), "核心类型无效");
    ensure!(i.name.len() <= 256 && i.path.len() <= 2048 && !i.path.chars().any(char::is_control), "名称或路径无效");
    ensure!(i.port > 0 && valid_host(&i.host) && i.listen.parse::<std::net::IpAddr>().is_ok(), "地址无效或端口为零");

    if i.kind == "forward" {
        ensure!(supports(core, "forward", "", ""), "当前核心不支持端口转发");
        ensure!(valid_host(&i.forward_host) && i.forward_port > 0, "转发目标无效");
        ensure!(matches!(i.network.as_str(), "" | "tcp" | "udp"), "转发网络须为 tcp、udp 或双栈");
        ensure!(i.tls.is_empty() && i.transport.is_empty(), "端口转发不使用 TLS/传输");
        return Ok(());
    }

    ensure!(
        supports(core, &i.kind, &i.transport, &i.tls),
        "协议组合不被当前核心支持：{} / {} / {}",
        i.kind,
        if i.transport.is_empty() { "tcp" } else { &i.transport },
        if i.tls.is_empty() { "none" } else { &i.tls }
    );

    // Reality transport limits differ by core (Xray RAW/gRPC/XHTTP; SB/Biao no WS/QUIC).
    if i.tls == "reality" && !reality_transport_ok(core, &i.transport) {
        bail!(
            "Reality 不支持当前传输：{} / {}",
            if i.transport.is_empty() { "tcp" } else { &i.transport },
            core
        );
    }
    if i.kind == "vmess" && i.transport == "xhttp" && core == CORE_BIAO {
        // Keep legacy restriction from original panel for share URI compatibility.
        // Server-side deploy is fine; URI export still blocked in server.rs.
    }
    if matches!(i.transport.as_str(), "ws" | "http" | "httpupgrade" | "xhttp") {
        ensure!(i.path.starts_with('/'), "传输路径须以 / 开头");
    }
    if i.transport == "grpc" {
        ensure!(!grpc_service_name(&i.path).is_empty() && i.path.len() <= 128, "gRPC 请在路径栏填写 service_name");
    }
    if i.kind == "shadowsocks" {
        ensure!(i.tls.is_empty() && i.transport.is_empty(), "SS 不支持此 TLS/传输选项");
        return Ok(());
    }
    if i.tls.is_empty() {
        ensure!(core == CORE_XRAY && matches!(i.kind.as_str(), "vmess" | "vless"), "需要 TLS 或 Reality");
        return Ok(());
    }
    ensure!(valid_host(&i.sni), "请填写 SNI");
    match i.tls.as_str() {
        "tls" => ensure!(
            !i.cert.is_empty()
                && i.cert.len() <= 80
                && i.cert.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "证书别名无效"
        ),
        "reality" => ensure!(
            i.kind == "vless"
                && i.transport != "ws"
                && i.private_key.len() == 43
                && i.public_key.len() == 43
                && i.private_key
                    .bytes()
                    .chain(i.public_key.bytes())
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
                && i.sid.len() <= 16
                && i.sid.len() % 2 == 0
                && i.sid.bytes().all(|b| b.is_ascii_hexdigit()),
            "Reality 参数不匹配"
        ),
        _ => bail!("需要 TLS 或 Reality"),
    }
    Ok(())
}

pub fn check_args(core: &str, config_path: &str) -> Vec<String> {
    if core == CORE_XRAY {
        vec!["run".into(), "-test".into(), "-c".into(), config_path.into()]
    } else {
        vec!["check".into(), "-c".into(), config_path.into()]
    }
}

pub fn run_args(core: &str, config_path: &str, working_dir: &str) -> Vec<String> {
    if core == CORE_XRAY {
        vec!["run".into(), "-c".into(), config_path.into()]
    } else {
        vec![
            "run".into(),
            "-D".into(),
            working_dir.into(),
            "-c".into(),
            config_path.into(),
        ]
    }
}

pub fn version_ok(core: &str, output: &str) -> bool {
    match core {
        CORE_XRAY => output.contains("Xray"),
        CORE_SING => output.contains("sing-box version") || output.lines().next().unwrap_or("").starts_with("sing-box"),
        _ => output.contains("Biao-Box") || output.contains("sing-box"),
    }
}

/// Build core config JSON for the selected core.
pub fn build_config(core: &str, plan: &Plan) -> Result<Value> {
    ensure!(valid_core(core), "核心类型无效");
    if core == CORE_XRAY {
        build_xray(plan)
    } else {
        build_singbox(core, plan)
    }
}

fn build_singbox(core: &str, plan: &Plan) -> Result<Value> {
    let mut ins = vec![];
    let mut outs = vec![json!({"type": "direct", "tag": "local"})];
    let mut rules = vec![];
    let mut names = vec![];
    let mut single = vec![];
    for (i, accounts, exit) in &plan.entries {
        validate_inbound(core, i)?;
        if i.kind == "forward" {
            let tag = format!("fwd-{}", i.port);
            let mut v = json!({
                "type": "direct",
                "tag": tag,
                "listen": i.listen,
                "listen_port": i.port,
                "override_address": i.forward_host,
                "override_port": i.forward_port,
            });
            if !i.network.is_empty() {
                v["network"] = json!(i.network);
            }
            // Port-forward does not need users; still emit inbound.
            if !exit.kind.is_empty() {
                let out = format!("out-{}", i.port);
                push_exit(&mut outs, &mut rules, exit, &tag, &out)?;
            }
            ins.push(v);
            continue;
        }
        if accounts.is_empty() {
            continue;
        }
        let tag = if i.kind == "shadowsocks" {
            let t = format!("single-{}", accounts[0].name);
            single.push(t.clone());
            t
        } else {
            format!("in-{}", i.port)
        };
        let mut v = json!({"type": i.kind, "tag": tag, "listen": i.listen, "listen_port": i.port});
        let mut users = vec![];
        for a in accounts {
            if i.kind != "shadowsocks" {
                names.push(&a.name);
            }
            let mut user = json!({"name": a.name});
            if matches!(i.kind.as_str(), "vmess" | "vless" | "tuic") {
                user["uuid"] = json!(parts(&a.key).0);
            }
            if !matches!(i.kind.as_str(), "vless" | "vmess") {
                user["password"] = json!(parts(&a.key).1);
            }
            if i.kind == "naive" {
                user = json!({"username": a.name, "password": parts(&a.key).1});
            }
            if i.kind == "hysteria" {
                user = json!({"name": a.name, "auth_str": parts(&a.key).1});
            }
            users.push(user);
        }
        if i.kind == "shadowsocks" {
            ensure!(accounts.len() == 1, "SS 单用户入站");
            v["method"] = json!("aes-256-gcm");
            v["password"] = json!(accounts[0].key);
        } else if i.kind == "hysteria" {
            v["up_mbps"] = json!(100);
            v["down_mbps"] = json!(100);
            v["users"] = json!(users);
        } else {
            v["users"] = json!(users);
        }
        if i.tls == "tls" {
            v["tls"] = json!({
                "enabled": true,
                "server_name": i.sni,
                "certificate_path": format!("/opt/rust-nodesub/certs/{}.crt", i.cert),
                "key_path": format!("/opt/rust-nodesub/certs/{}.key", i.cert)
            });
        } else if i.tls == "reality" {
            v["tls"] = json!({
                "enabled": true,
                "server_name": i.sni,
                "reality": {
                    "enabled": true,
                    "handshake": {"server": i.sni, "server_port": 443},
                    "private_key": i.private_key,
                    "short_id": [i.sid]
                }
            });
        }
        if !i.transport.is_empty() {
            let mut t = json!({"type": i.transport});
            if matches!(i.transport.as_str(), "ws" | "http" | "httpupgrade" | "xhttp") {
                t["path"] = json!(i.path);
            }
            if i.transport == "grpc" {
                t["service_name"] = json!(grpc_service_name(&i.path));
            }
            if i.transport == "xhttp" {
                t["mode"] = json!("auto");
            }
            if i.transport == "http" {
                t["host"] = json!([i.sni]);
            }
            v["transport"] = t;
        }
        if !exit.kind.is_empty() {
            let out = format!("out-{}", i.port);
            push_exit(&mut outs, &mut rules, exit, &tag, &out)?;
        }
        ins.push(v);
    }
    let mut cfg = json!({"log": {"level": "warn"}, "inbounds": ins, "outbounds": outs, "route": {"rules": rules, "final": "local"}});
    if plan.stats != 0 && core != CORE_XRAY {
        cfg["experimental"] = json!({
            "v2ray_api": {
                "listen": format!("127.0.0.1:{}", plan.stats),
                "stats": {"enabled": true, "users": names, "inbounds": single}
            }
        });
    }
    Ok(cfg)
}

fn push_exit(outs: &mut Vec<Value>, rules: &mut Vec<Value>, exit: &Exit, inbound_tag: &str, out_tag: &str) -> Result<()> {
    if exit.kind == "pool" {
        ensure!(exit.children.len() >= 2, "出口池不完整");
        let mut children = Vec::new();
        for (index, child) in exit.children.iter().enumerate() {
            let t = format!("{out_tag}-{index}");
            outs.push(child.entry(&t)?);
            children.push(t);
        }
        outs.push(json!({"type": "urltest", "tag": out_tag, "outbounds": children, "interval": "5m", "tolerance": 80}));
    } else if exit.kind == "chain" {
        ensure!(exit.children.len() >= 1, "链式中转至少一跳");
        // children order is hop order: first child is dialed first.
        // detour is the upstream used to reach this outbound, so a later hop
        // detours through the previous hop. Route the inbound to the last hop.
        let last = exit.children.len() - 1;
        let mut prev_tag = String::new();
        for (index, child) in exit.children.iter().enumerate() {
            let t = if index == last {
                out_tag.to_string()
            } else {
                format!("{out_tag}-hop{index}")
            };
            let mut e = child.entry(&t)?;
            if !prev_tag.is_empty() {
                e["detour"] = json!(prev_tag);
            }
            outs.push(e);
            prev_tag = t;
        }
    } else {
        outs.push(exit.entry(out_tag)?);
    }
    rules.push(json!({"inbound": [inbound_tag], "action": "route", "outbound": out_tag}));
    Ok(())
}

fn build_xray(plan: &Plan) -> Result<Value> {
    let mut inbounds = vec![];
    let mut outbounds = vec![json!({"protocol": "freedom", "tag": "local"})];
    let mut routing_rules = vec![];
    for (i, accounts, exit) in &plan.entries {
        validate_inbound(CORE_XRAY, i)?;
        if i.kind == "forward" {
            let tag = format!("fwd-{}", i.port);
            let network = match i.network.as_str() {
                "tcp" => "tcp",
                "udp" => "udp",
                _ => "tcp,udp",
            };
            inbounds.push(json!({
                "tag": tag,
                "listen": i.listen,
                "port": i.port,
                "protocol": "dokodemo-door",
                "settings": {
                    "address": i.forward_host,
                    "port": i.forward_port,
                    "network": network,
                    "followRedirect": false
                }
            }));
            if !exit.kind.is_empty() {
                let out = format!("out-{}", i.port);
                push_xray_exit(&mut outbounds, &mut routing_rules, exit, &tag, &out)?;
            }
            continue;
        }
        if accounts.is_empty() {
            continue;
        }
        let tag = format!("in-{}", i.port);
        let mut inbound = json!({
            "tag": tag,
            "listen": i.listen,
            "port": i.port,
            "protocol": i.kind,
        });
        match i.kind.as_str() {
            "shadowsocks" => {
                ensure!(accounts.len() == 1, "SS 单用户入站");
                inbound["settings"] = json!({
                    "method": "aes-256-gcm",
                    "password": accounts[0].key,
                    "network": "tcp,udp"
                });
            }
            "vmess" | "vless" => {
                let clients: Vec<Value> = accounts
                    .iter()
                    .map(|a| {
                        let mut c = json!({"id": parts(&a.key).0});
                        if i.kind == "vmess" {
                            c["alterId"] = json!(0);
                        }
                        c["email"] = json!(a.name);
                        c
                    })
                    .collect();
                let mut settings = json!({"clients": clients});
                if i.kind == "vless" {
                    settings["decryption"] = json!("none");
                }
                inbound["settings"] = settings;
            }
            "trojan" => {
                let clients: Vec<Value> = accounts
                    .iter()
                    .map(|a| json!({"password": parts(&a.key).1, "email": a.name}))
                    .collect();
                inbound["settings"] = json!({"clients": clients});
            }
            _ => bail!("Xray 不支持协议 {}", i.kind),
        }
        let network = if i.transport.is_empty() {
            "tcp"
        } else if i.transport == "xhttp" {
            "xhttp"
        } else {
            i.transport.as_str()
        };
        let mut stream = json!({"network": network});
        match network {
            "ws" => {
                stream["wsSettings"] = json!({"path": i.path});
            }
            "httpupgrade" => {
                stream["httpupgradeSettings"] = json!({"path": i.path});
            }
            "grpc" => {
                stream["grpcSettings"] = json!({"serviceName": grpc_service_name(&i.path)});
            }
            "xhttp" | "splithttp" => {
                stream["xhttpSettings"] = json!({"path": i.path, "mode": "auto"});
            }
            "kcp" => {
                stream["kcpSettings"] = json!({});
            }
            _ => {}
        }
        if i.tls == "tls" {
            stream["security"] = json!("tls");
            stream["tlsSettings"] = json!({
                "serverName": i.sni,
                "certificates": [{
                    "certificateFile": format!("/opt/rust-nodesub/certs/{}.crt", i.cert),
                    "keyFile": format!("/opt/rust-nodesub/certs/{}.key", i.cert)
                }]
            });
        } else if i.tls == "reality" {
            stream["security"] = json!("reality");
            stream["realitySettings"] = json!({
                "show": false,
                "dest": format!("{}:443", i.sni),
                "xver": 0,
                "serverNames": [i.sni],
                "privateKey": i.private_key,
                "shortIds": [i.sid]
            });
        } else {
            stream["security"] = json!("none");
        }
        inbound["streamSettings"] = stream;
        if !exit.kind.is_empty() {
            let out = format!("out-{}", i.port);
            push_xray_exit(&mut outbounds, &mut routing_rules, exit, &tag, &out)?;
        }
        inbounds.push(inbound);
    }
    Ok(json!({
        "log": {"loglevel": "warning"},
        "inbounds": inbounds,
        "outbounds": outbounds,
        "routing": {"domainStrategy": "AsIs", "rules": routing_rules}
    }))
}

fn push_xray_exit(outbounds: &mut Vec<Value>, rules: &mut Vec<Value>, exit: &Exit, inbound_tag: &str, out_tag: &str) -> Result<()> {
    if exit.kind == "chain" {
        ensure!(!exit.children.is_empty(), "链式中转至少一跳");
        // children order is hop order. dialerProxy is the outbound used to dial
        // this one, so a later hop is dialed through the previous hop.
        let last = exit.children.len() - 1;
        let mut prev = String::new();
        for (index, child) in exit.children.iter().enumerate() {
            let t = if index == last { out_tag.to_string() } else { format!("{out_tag}-hop{index}") };
            let mut ob = xray_outbound(child, &t)?;
            if !prev.is_empty() {
                ob["streamSettings"] = ob.get("streamSettings").cloned().unwrap_or_else(|| json!({}));
                ob["streamSettings"]["sockopt"] = json!({"dialerProxy": prev});
            }
            outbounds.push(ob);
            prev = t;
        }
    } else if exit.kind == "pool" {
        // Xray has no urltest; fall back to first child and note in tag.
        ensure!(!exit.children.is_empty(), "出口池不完整");
        outbounds.push(xray_outbound(&exit.children[0], out_tag)?);
    } else {
        outbounds.push(xray_outbound(exit, out_tag)?);
    }
    rules.push(json!({
        "type": "field",
        "inboundTag": [inbound_tag],
        "outboundTag": out_tag
    }));
    Ok(())
}

fn xray_outbound(exit: &Exit, tag: &str) -> Result<Value> {
    exit.validate()?;
    if exit.kind == "node" {
        let t = exit.raw["type"].as_str().unwrap_or("");
        let server = exit.raw["server"].as_str().unwrap_or("");
        let port = exit.raw["server_port"].as_u64().unwrap_or(0);
        ensure!(valid_host(server) && port > 0, "节点无效");
        let mut ob = json!({"tag": tag, "protocol": t, "settings": {}, "streamSettings": {"network": "tcp", "security": "none"}});
        match t {
            "shadowsocks" => {
                ob["settings"] = json!({
                    "address": server,
                    "port": port,
                    "method": exit.raw["method"].as_str().unwrap_or("aes-256-gcm"),
                    "password": exit.raw["password"].as_str().unwrap_or("")
                });
            }
            "socks" => {
                ob["settings"] = json!({"address": server, "port": port});
            }
            "http" => {
                ob["protocol"] = json!("http");
                ob["settings"] = json!({"address": server, "port": port});
            }
            "vless" | "vmess" | "trojan" => {
                // Best-effort from sing-box-shaped raw.
                let uuid = exit.raw["uuid"].as_str().unwrap_or("");
                let password = exit.raw["password"].as_str().unwrap_or("");
                if t == "trojan" {
                    ob["settings"] = json!({"address": server, "port": port, "password": password});
                } else {
                    let mut flat = json!({"address": server, "port": port, "id": uuid});
                    if t == "vmess" {
                        flat["security"] = json!("aes-128-gcm");
                    }
                    if t == "vless" {
                        flat["encryption"] = json!("none");
                    }
                    ob["settings"] = flat;
                }
                if exit.raw.get("tls").and_then(|v| v["enabled"].as_bool()) == Some(true) {
                    let sni = exit.raw["tls"]["server_name"].as_str().unwrap_or(server);
                    if exit.raw["tls"].get("reality").and_then(|v| v["enabled"].as_bool()) == Some(true) {
                        ob["streamSettings"]["security"] = json!("reality");
                        ob["streamSettings"]["realitySettings"] = json!({
                            "serverName": sni,
                            "fingerprint": "chrome",
                            "publicKey": exit.raw["tls"]["reality"]["public_key"],
                            "shortId": exit.raw["tls"]["reality"]["short_id"],
                        });
                    } else {
                        ob["streamSettings"]["security"] = json!("tls");
                        ob["streamSettings"]["tlsSettings"] = json!({"serverName": sni, "fingerprint": "chrome"});
                    }
                }
                if let Some(tr) = exit.raw.get("transport") {
                    let ty = tr["type"].as_str().unwrap_or("tcp");
                    ob["streamSettings"]["network"] = json!(if ty.is_empty() { "tcp" } else { ty });
                    if ty == "ws" {
                        ob["streamSettings"]["wsSettings"] = json!({"path": tr["path"]});
                    }
                    if ty == "xhttp" {
                        ob["streamSettings"]["network"] = json!("xhttp");
                        ob["streamSettings"]["xhttpSettings"] = json!({"path": tr["path"], "mode": "auto"});
                    }
                    if ty == "grpc" {
                        ob["streamSettings"]["grpcSettings"] = json!({"serviceName": tr.get("service_name").and_then(|v|v.as_str()).unwrap_or(tr["path"].as_str().unwrap_or(""))});
                    }
                }
            }
            _ => bail!("Xray 出口暂不支持 {}", t),
        }
        return Ok(ob);
    }
    let protocol = if exit.kind == "https" { "http" } else { exit.kind.as_str() };
    ensure!(matches!(protocol, "http" | "socks"), "出口无效");
    let mut settings = json!({"address": exit.host, "port": exit.port});
    if !exit.username.is_empty() {
        settings["user"] = json!(exit.username);
        settings["pass"] = json!(exit.password);
    }
    let mut ob = json!({"tag": tag, "protocol": protocol, "settings": settings});
    if exit.kind == "https" {
        ob["streamSettings"] = json!({"network": "tcp", "security": "tls", "tlsSettings": {"serverName": exit.host}});
    }
    Ok(ob)
}

pub fn matrix_json(core: &str) -> Value {
    let rows: Vec<Value> = matrix(core)
        .iter()
        .map(|c| {
            {
            let reality_transports: Vec<&str> = if c.securities.contains(&"reality") {
                c.transports.iter().copied().filter(|t| reality_transport_ok(core, t)).collect()
            } else { Vec::new() };
            json!({
                "protocol": c.protocol,
                "transports": c.transports,
                "securities": c.securities,
                "reality_transports": reality_transports,
            })
            }
        })
        .collect();
    json!({
        "core": core,
        "release": default_release(core),
        "protocols": rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Inbound;

    #[test]
    fn matrices_cover_forward() {
        for core in [CORE_BIAO, CORE_SING, CORE_XRAY] {
            assert!(supports(core, "forward", "", ""));
            assert!(supports(core, "vless", "", "tls") || supports(core, "vless", "ws", "tls") || supports(core, "vless", "", "reality") || supports(core, "vless", "xhttp", "tls") || supports(core, "vless", "ws", "tls"));
        }
        assert!(!supports(CORE_SING, "vless", "xhttp", "tls"));
        assert!(supports(CORE_BIAO, "vless", "xhttp", "tls"));
        assert!(supports(CORE_XRAY, "vless", "xhttp", "reality") || supports(CORE_XRAY, "vless", "xhttp", "tls"));
        assert!(!supports(CORE_XRAY, "hysteria2", "", "tls"));
        assert!(!supports(CORE_XRAY, "vless", "httpupgrade", "reality"));
        assert!(!supports(CORE_XRAY, "vless", "kcp", "reality"));
        assert!(supports(CORE_XRAY, "vless", "grpc", "reality"));
        assert!(!supports(CORE_SING, "vless", "quic", "reality"));
        assert!(!supports(CORE_BIAO, "vless", "quic", "reality"));
        assert!(supports(CORE_SING, "vless", "httpupgrade", "reality"));
        assert!(supports(CORE_BIAO, "vless", "xhttp", "reality"));
    }

    #[test]
    fn forward_config_sing() {
        let i = Inbound {
            name: "pf".into(),
            kind: "forward".into(),
            listen: "127.0.0.1".into(),
            port: 19090,
            host: "127.0.0.1".into(),
            forward_host: "1.1.1.1".into(),
            forward_port: 443,
            network: "tcp".into(),
            ..Default::default()
        };
        validate_inbound(CORE_SING, &i).unwrap();
        let plan = Plan {
            entries: vec![(i, vec![], Exit::default())],
            ..Default::default()
        };
        let cfg = build_config(CORE_SING, &plan).unwrap();
        assert_eq!(cfg["inbounds"][0]["type"], "direct");
        assert_eq!(cfg["inbounds"][0]["override_port"], 443);
    }

    #[test]
    fn forward_config_xray() {
        let i = Inbound {
            name: "pf".into(),
            kind: "forward".into(),
            listen: "127.0.0.1".into(),
            port: 19091,
            host: "127.0.0.1".into(),
            forward_host: "1.1.1.1".into(),
            forward_port: 443,
            network: "".into(),
            ..Default::default()
        };
        let plan = Plan {
            entries: vec![(i, vec![], Exit::default())],
            ..Default::default()
        };
        let cfg = build_config(CORE_XRAY, &plan).unwrap();
        assert_eq!(cfg["inbounds"][0]["protocol"], "dokodemo-door");
    }

    #[test]
    fn chain_adds_detour() {
        let mut hop1 = Exit {
            kind: "socks".into(),
            host: "10.0.0.1".into(),
            port: 1080,
            ..Default::default()
        };
        let hop2 = Exit {
            kind: "socks".into(),
            host: "10.0.0.2".into(),
            port: 1080,
            ..Default::default()
        };
        hop1.kind = "chain".into();
        // build via push_exit path
        let entry = Inbound {
            name: "a".into(),
            kind: "shadowsocks".into(),
            listen: "127.0.0.1".into(),
            port: 18000,
            host: "example.com".into(),
            ..Default::default()
        };
        let account = Account {
            name: "u".into(),
            key: "0123456789abcdef0123456789abcdef".into(),
        };
        let chain = Exit {
            kind: "chain".into(),
            children: vec![
                Exit { kind: "socks".into(), host: "10.0.0.1".into(), port: 1080, ..Default::default() },
                Exit { kind: "socks".into(), host: "10.0.0.2".into(), port: 1080, ..Default::default() },
            ],
            ..Default::default()
        };
        let plan = Plan {
            entries: vec![(entry, vec![account], chain)],
            ..Default::default()
        };
        let cfg = build_config(CORE_SING, &plan).unwrap();
        let outs = cfg["outbounds"].as_array().unwrap();
        let chained: Vec<_> = outs.iter().filter(|o| o["tag"].as_str().unwrap_or("").starts_with("out-18000")).collect();
        assert!(chained.len() >= 2);
        assert!(outs.iter().any(|o| o.get("detour").is_some()));
        let _ = hop1;
        let _ = hop2;
    }

    #[test]
    fn chain_follows_children_order() {
        let entry = Inbound {
            name: "a".into(),
            kind: "shadowsocks".into(),
            listen: "127.0.0.1".into(),
            port: 18001,
            host: "example.com".into(),
            ..Default::default()
        };
        let account = Account {
            name: "u".into(),
            key: "0123456789abcdef0123456789abcdef".into(),
        };
        let chain = Exit {
            kind: "chain".into(),
            children: vec![
                Exit { kind: "socks".into(), host: "10.0.0.1".into(), port: 1080, ..Default::default() },
                Exit { kind: "socks".into(), host: "10.0.0.2".into(), port: 1081, ..Default::default() },
            ],
            ..Default::default()
        };
        let plan = Plan {
            entries: vec![(entry, vec![account], chain)],
            ..Default::default()
        };
        let sing = build_config(CORE_SING, &plan).unwrap();
        let outs = sing["outbounds"].as_array().unwrap();
        let first = outs.iter().find(|o| o["tag"] == "out-18001-hop0").unwrap();
        let last = outs.iter().find(|o| o["tag"] == "out-18001").unwrap();
        assert_eq!(first["server_port"], 1080);
        assert!(first.get("detour").is_none());
        assert_eq!(last["server_port"], 1081);
        assert_eq!(last["detour"], "out-18001-hop0");
        assert_eq!(sing["route"]["rules"][0]["outbound"], "out-18001");

        let xray = build_config(CORE_XRAY, &plan).unwrap();
        let outs = xray["outbounds"].as_array().unwrap();
        let first = outs.iter().find(|o| o["tag"] == "out-18001-hop0").unwrap();
        let last = outs.iter().find(|o| o["tag"] == "out-18001").unwrap();
        assert_eq!(first["settings"]["port"], 1080);
        assert!(first.pointer("/streamSettings/sockopt/dialerProxy").is_none());
        assert_eq!(last["settings"]["port"], 1081);
        assert_eq!(last["streamSettings"]["sockopt"]["dialerProxy"], "out-18001-hop0");
        assert_eq!(xray["routing"]["rules"][0]["outboundTag"], "out-18001");
    }
}
