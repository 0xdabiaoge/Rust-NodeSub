use anyhow::{ensure,Context,Result};
use nodesub::*;
use futures_util::{StreamExt,SinkExt};
use tokio_tungstenite::{connect_async,tungstenite::{client::IntoClientRequest,Message}};
use std::{fs,path::Path,process::Command,time::Duration};
use serde::{Deserialize,Serialize};
use tokio::time::{timeout,sleep};
mod releases;
mod agent_update;
mod probe;
const HOME:&str="/opt/rust-nodesub";
const CORE:&str="/opt/rust-nodesub/bin/nodesub-biao-box";
fn current_core()->String{
 fs::read_to_string("core.kind").unwrap_or_else(|_|cores::CORE_BIAO.into()).trim().to_string()
}
fn core_bin()->String{
 let core=current_core();
 let path=format!("/opt/rust-nodesub/bin/{}",cores::binary_name(&core));
 if Path::new(&path).exists(){path}else{CORE.to_string()}
}

#[derive(Clone,PartialEq,prost::Message)]
struct QueryStats{}
#[derive(Clone,PartialEq,prost::Message)]
struct Stat{
 #[prost(string,tag="1")]name:String,
 #[prost(int64,tag="2")]value:i64,
}
#[derive(Clone,PartialEq,prost::Message)]
struct Stats{#[prost(message,repeated,tag="1")] entries:Vec<Stat>}
#[derive(Default,Deserialize,Serialize,Clone)]
#[serde(default)]
struct Ledger{config_hash:String,ledger_id:String,pid:String,previous:Usage,totals:Usage,applied:String,port:u16}
fn save(path:&str,bytes:&[u8])->Result<()>{
 use std::io::Write;
 use std::os::unix::fs::PermissionsExt;
 let tmp=format!("{path}.next");
 use std::os::unix::fs::OpenOptionsExt;
 let mode=if path=="core.kind"{0o644}else{0o600};
 let mut file=fs::OpenOptions::new().create(true).truncate(true).write(true).mode(mode).custom_flags(libc::O_NOFOLLOW).open(&tmp)?;file.write_all(bytes)?;file.sync_all()?;
 if path=="core.json" || path=="candidate.json" || path.starts_with("certs/") {
  ensure!(Command::new("chgrp").args(["nodesubcore",&tmp]).status()?.success(),"chgrp failed");
  fs::set_permissions(&tmp,fs::Permissions::from_mode(0o640))?;
 }
 if path=="core.kind"{
  fs::set_permissions(&tmp,fs::Permissions::from_mode(0o644))?;
 }
 fs::rename(tmp,path)?;
 let parent=Path::new(path).parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
 fs::File::open(parent)?.sync_all()?;Ok(())
}
fn account()->Result<(u32,u32)>{
 let number=|flag:&str|->Result<u32>{
  let out=Command::new("id").args([flag,"nodesubcore"]).output()?;
  ensure!(out.status.success(),"缺少受管核心账户");
  let n=std::str::from_utf8(&out.stdout)?.trim().parse::<u32>()?;
  ensure!(n!=0,"受管核心不能使用 root");Ok(n)
 };
 Ok((number("-u")?,number("-g")?))
}
fn service(action:&str)->Result<()>{
 let status=if Path::new("/run/systemd/system").exists(){
  Command::new("systemctl").args([action,"nodesub-core"]).status()?
 }else{Command::new("rc-service").args(["nodesub-core",action]).status()?};
 ensure!(status.success(),"service failed");Ok(())
}
fn prepare_certs(plan:&Plan)->Result<()>{
 for (alias,(cert,key)) in &plan.certificates{
  ensure!(alias.len()==67&&alias.starts_with("ns_")&&alias[3..].bytes().all(|b|b.is_ascii_hexdigit()),"证书别名无效");
  for (ext,body) in [("crt",cert),("key",key)]{
   let path=format!("certs/{alias}.{ext}");
   if Path::new(&path).try_exists()?{
    ensure!(fs::read_to_string(&path)?==*body,"不覆盖同名证书");
   }else{save(&path,body.as_bytes())?}
  }
 }
 for (i,accounts,_) in &plan.entries{
  if accounts.is_empty(){continue}
  if i.tls!="tls"{continue}
  let path=format!("certs/{}.crt",i.cert);
  let check=if i.sni.parse::<std::net::IpAddr>().is_ok(){"-checkip"}else{"-checkhost"};
  ensure!(Command::new("openssl").args(["x509","-in",&path,"-noout","-checkend","0"]).output()?.status.success(),"证书不可用或已过期");
  let out=Command::new("openssl").args(["x509","-in",&path,"-noout",check,&i.sni]).env("LC_ALL","C").output()?;
  ensure!(out.status.success()&&String::from_utf8_lossy(&out.stdout).contains("does match certificate"),"证书不可用、已过期或域名不符");
 }
 Ok(())
}
fn cert_status(p:&Plan)->std::collections::BTreeMap<String,String>{
 let mut dates=std::collections::BTreeMap::new();
 for (i,_,_) in &p.entries{
  if i.tls!="tls"{continue}
  let path=format!("certs/{}.crt",i.cert);
  let ip=i.sni.parse::<std::net::IpAddr>().is_ok();
  let window=if ip{"86400"}else{"2592000"};
  if let Ok(o)=Command::new("openssl").args(["x509","-in",&path,"-noout","-enddate","-checkend",window]).output(){
   let prefix=if o.status.success(){""}else if ip{"24 小时内到期或读取失败 "}else{"30 天内到期或读取失败 "};
   dates.insert(i.cert.clone(),format!("{}{}",prefix,String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("未知")));
  }
 }
 dates
}
fn generation()->Option<String>{
 let boot=fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
 let core=current_core();
 let expected=cores::run_args(&core,&format!("{HOME}/core.json"),&format!("{HOME}/runtime"));
 let prefix=core_bin();
 let mut want=vec![prefix.clone()];
 want.extend(expected);
 let needle=want.join("\0")+"\0";
 for item in fs::read_dir("/proc").ok()?.flatten(){
  if !item.file_name().to_string_lossy().bytes().all(|b|b.is_ascii_digit()){continue}
  let path=item.path();
  if !fs::read(path.join("cmdline")).is_ok_and(|b|b.as_slice()==needle.as_bytes()){continue}
  let stat=fs::read_to_string(path.join("stat")).ok()?;
  return Some(format!("{}:{}:{}",boot.trim(),item.file_name().to_string_lossy(),stat.rsplit_once(')')?.1.split_whitespace().nth(19)?))
 }
 None
}

impl Ledger{
 fn current(&self,digest:&str)->bool{
  !digest.is_empty()&&self.applied==digest&&generation().is_some()&&
    fs::read_to_string("core.json").is_ok_and(|body|hash(&body)==self.config_hash)
 }
 fn count(&mut self,pid:String,stats:Stats){
  if self.pid!=pid{self.previous.clear();self.pid=pid;}
  for stat in stats.entries{
   let parts:Vec<_>=stat.name.split(">>>").collect();
   if parts.len()!=4||parts[2]!="traffic"||stat.value<0{continue}
   let name=match parts[0]{
    "user"=>parts[1],
    "inbound"=>match parts[1].strip_prefix("single-"){Some(n)=>n,None=>continue},
    _=>continue
   };
   let dir=match parts[3]{"uplink"=>"up","downlink"=>"down",_=>continue};
   let k=format!("{name}/{dir}");let n=stat.value as u64;
   let last=self.previous.entry(k.clone()).or_default();
   let delta=if n<*last{n}else{n-*last};
   let total=self.totals.entry(k).or_default();*total=total.saturating_add(delta);*last=n;
  }
 }
 fn persist(&self)->Result<()>{save("ledger.json",&serde_json::to_vec(self)?)}
 async fn sample(&mut self)->Result<()>{
  ensure!(self.port!=0,"off");
  let pid=generation().context("not running")?;
  let endpoint=tonic::transport::Endpoint::from_shared(format!("http://127.0.0.1:{}",self.port))?;
  let mut client=tonic::client::Grpc::new(endpoint.connect().await?);
  client.ready().await?;
  let path=tonic::codegen::http::uri::PathAndQuery::from_static("/experimental.v2rayapi.StatsService/QueryStats");
  let result:tonic::Response<Stats>=client.unary(tonic::Request::new(QueryStats{}),path,tonic::codec::ProstCodec::default()).await?;
  ensure!(generation()==Some(pid.clone()),"core changed");
  self.count(pid,result.into_inner());self.persist()
 }
 async fn apply(&mut self,p:&Plan,digest:String,tags:&str)->Result<()>{
  if self.current(&digest){return Ok(())}
  let core_kind=if p.core.is_empty(){cores::CORE_BIAO}else{p.core.as_str()};
  if core_kind!=cores::CORE_XRAY{
   ensure!(p.stats==0||tags.contains("with_v2ray_api"),"当前核心未编译 with_v2ray_api");
  }else{
   ensure!(p.stats==0,"Xray 核心暂不支持面板内置 v2ray_api 计量，请将统计端口设为 0");
  }
  let cfg=config(p)?;
  prepare_certs(p)?;
  let bytes=serde_json::to_vec_pretty(&cfg)?;
  let old=fs::read("core.json").ok();
  
  let open=listeners();
  let prior_ports:std::collections::BTreeSet<u16>=old.as_ref().and_then(|b|serde_json::from_slice(b).ok()).map(|c|watched(&c).into_iter().map(|(_,_,p)|p).collect()).unwrap_or_default();
  for (expect_udp, expect_tcp, port) in watched(&cfg){
   let conflict=(expect_tcp&&open.contains(&(false,port)))||(expect_udp&&open.contains(&(true,port)));
   ensure!(!conflict||prior_ports.contains(&port),"系统端口 {} 已占用",port);
  }
  save("candidate.json",&bytes)?;
  let (uid,gid)=account()?;
  let core=if p.core.is_empty(){cores::CORE_BIAO.to_string()}else{p.core.clone()};
  if Path::new("core.kind").exists(){
   let _=save("previous.kind",&fs::read("core.kind")?);
  }
  save("core.kind",core.as_bytes())?;
  let bin=core_bin();
  let args=cores::check_args(&core,"candidate.json");
  let valid=timeout(Duration::from_secs(30),tokio::process::Command::new(&bin).uid(uid).gid(gid).args(&args).kill_on_drop(true).output()).await??;
  ensure!(valid.status.success(),format!("核心拒绝候选配置：{}",String::from_utf8_lossy(&valid.stderr)));
  if let Some(ref b)=old{save("previous.json",b)?}
  if self.port!=0{let _=timeout(Duration::from_secs(3),self.sample()).await;}
  save(".apply",if old.is_some(){b"prior"}else{b"empty"})?;
  save("core.json",&bytes)?;
  let started=service("restart").is_ok();
  sleep(Duration::from_secs(2)).await;
  let gen=generation();
  let checks=inspect();
  if !started||gen.is_none()||checks.values().any(|ok|!*ok){
   let detail=if !started{
    "systemctl restart 失败".to_string()
   }else if gen.is_none(){
    format!("进程未按预期启动（core={}）", current_core())
   }else{
    format!("端口检查失败 {:?}", checks)
   };
   recover_apply()?;
   anyhow::bail!("启动失败，已恢复原配置：{detail}")
  }
  self.config_hash=hash(std::str::from_utf8(&bytes)?);self.applied=digest;self.port=p.stats;self.persist()?;
  fs::remove_file(".apply")?;Ok(())
 }
}
fn recover_apply()->Result<()>{
 if !Path::new(".apply").exists(){return Ok(())}
 service("stop").or_else(|e|if generation().is_none(){Ok(())}else{Err(e)})?;
 match fs::read_to_string(".apply")?.as_str(){
  "prior"=>{
   save("core.json",&fs::read("previous.json")?)?;
   if Path::new("previous.kind").exists(){
    save("core.kind",&fs::read("previous.kind")?)?;
   }
   service("start")?;
  }
  "empty"=>if Path::new("core.json").exists(){fs::remove_file("core.json")?},
  _=>anyhow::bail!("配置恢复标记损坏")
 }
 let _=fs::remove_file("previous.kind");
 fs::remove_file(".apply")?;Ok(())
}
fn listeners()->std::collections::BTreeSet<(bool,u16)>{
 let mut result=std::collections::BTreeSet::new();
 for table in ["tcp","tcp6","udp","udp6"]{
  let udp=table.starts_with("udp");
  let Ok(rows)=fs::read_to_string(format!("/proc/net/{table}"))else{continue};
  for line in rows.lines().skip(1){
   let mut fields=line.split_whitespace();
   let Some(local)=fields.nth(1)else{continue};
   if !udp&&fields.nth(1)!=Some("0A"){continue}
   if let Some(p)=local.split_once(':').and_then(|(_,v)|u16::from_str_radix(v,16).ok()){result.insert((udp,p));}
  }
 }
 result
}
/// Returns (expect_udp, expect_tcp, port). Dual-stack forwards expect either.
fn watched(cfg:&serde_json::Value)->Vec<(bool,bool,u16)>{
 cfg["inbounds"].as_array().into_iter().flatten().filter_map(|v|{
  let ty=v["type"].as_str().or_else(||v["protocol"].as_str()).unwrap_or("");
  let port=v["listen_port"].as_u64().or_else(||v["port"].as_u64())? as u16;
  let transport=v["transport"]["type"].as_str()
   .or_else(||v["streamSettings"]["network"].as_str())
   .unwrap_or("");
  let network=v["network"].as_str()
   .or_else(||v["settings"]["network"].as_str())
   .unwrap_or("");
  let udp_proto=matches!(ty,"hysteria2"|"hysteria"|"tuic"|"naive")
   || matches!(transport,"quic"|"kcp");
  let forward=matches!(ty,"forward"|"direct"|"dokodemo-door");
  let (expect_udp, expect_tcp)=if forward{
   match network{
    "tcp"=> (false,true),
    "udp"=> (true,false),
    _=> (true,true), // dual: either socket proves the forward is up
   }
  }else if udp_proto{
   (true,false)
  }else{
   (false,true)
  };
  Some((expect_udp, expect_tcp, port))
 }).collect()
}
fn inspect()->std::collections::BTreeMap<String,bool>{
 let Ok(bytes)=fs::read("core.json")else{return Default::default()};
 let Ok(cfg)=serde_json::from_slice(&bytes)else{return Default::default()};
 let open=listeners();let running=generation().is_some();
 let mut checks=std::collections::BTreeMap::new();
 for (expect_udp, expect_tcp, port) in watched(&cfg){
  let udp_ok=open.contains(&(true,port));
  let tcp_ok=open.contains(&(false,port));
  let ok=running&&((expect_udp&&udp_ok)||(expect_tcp&&tcp_ok));
  checks.insert(port.to_string(),ok);
 }
 checks
}
#[tokio::main]
async fn main()->Result<()>{
 std::env::set_current_dir(HOME)?;
 if std::env::args().nth(1).as_deref()==Some("--check-core"){releases::tags()?;return Ok(())}
 let trial=std::env::args().nth(1).as_deref()==Some("--trial");
 let agent_hash=agent_update::start(trial)?;
 let mut confirmations=0;
 let mut agent_status=if trial{"新版验证中".to_string()}else{agent_update::last_error()};
 let addr=fs::read_to_string("endpoint")?;let addr=addr.trim();ensure!(addr.starts_with("wss://"),"WSS required");
 let token=fs::read_to_string("token")?;
 let interrupted=Path::new("bin/.transaction").exists()||Path::new(".apply").exists();
 releases::recover()?;
 recover_apply()?;

 let tags=releases::tags()?;
 let mut version=tags.lines().next().unwrap_or("").to_owned();ensure!(cores::version_ok(&current_core(),&tags),"unexpected binary");
 let mut ledger:Ledger=if Path::new("ledger.json").exists(){serde_json::from_slice(&fs::read("ledger.json")?)?}else{Ledger::default()};
 if ledger.ledger_id.is_empty(){ledger.ledger_id=id();ledger.persist()?;}
 if interrupted{ledger.applied.clear();ledger.persist()?;}
 let mut status="等待配置".to_string();
 let mut delivery:Option<Delivery>=fs::read("last-delivery.json").ok().and_then(|b|serde_json::from_slice(&b).ok());
 if interrupted{delivery=None}
 let mut contact=std::time::Instant::now();
 let mut sample=probe::Sample::default();
 let mut probe_job:Option<tokio::task::JoinHandle<probe::Sample>>=None;
 let mut stream=None;
 let mut rejected=String::new();
 let mut retry=std::time::Instant::now();
 let mut certificates=std::collections::BTreeMap::new();
 let mut cert_refresh=0;
 let mut disconnected=false;
 loop{
  if !rejected.is_empty()&&std::time::Instant::now()>=retry{rejected.clear()}
  if probe_job.as_ref().is_some_and(|job|job.is_finished()){
   sample=probe_job.take().unwrap().await.unwrap_or_default();
  }
  let metering=matches!(timeout(Duration::from_secs(4),ledger.sample()).await,Ok(Ok(())));
  if stream.is_none(){
   let mut req=addr.into_client_request()?;req.headers_mut().insert("authorization",token.trim().parse()?);
   match timeout(Duration::from_secs(8),connect_async(req)).await{
    Ok(Ok((s,_)))=>{stream=Some(s);eprintln!("wss connected");}
    Ok(Err(e))=>eprintln!("wss connect error: {e}"),
    Err(_)=>eprintln!("wss connect timeout"),
   }
  }
  if let Some(ws)=stream.as_mut(){
   let in_use=listeners();
   let unavailable=delivery.as_ref().map(|d|d.port_pool.iter().copied().filter(|p|in_use.contains(&(true,*p))||in_use.contains(&(false,*p))).collect()).unwrap_or_default();
   let low_ports=fs::read_to_string("/proc/sys/net/ipv4/ip_unprivileged_port_start").is_ok_and(|s|s.trim()=="0")||Path::new(".low-ports").is_file();
   let report=Report{agent_hash:agent_hash.clone(),agent_status:agent_status.clone(),low_ports,unavailable,ledger_id:ledger.ledger_id.clone(),latency:sample.latency.clone(),probe_at:sample.at,checks:inspect(),status:status.clone(),arch:std::env::consts::ARCH.into(),version:version.clone(),applied:if ledger.current(&ledger.applied){ledger.applied.clone()}else{String::new()},totals:ledger.totals.clone(),metering,certificates:certificates.clone()};
   let exchange=async{
    ws.send(Message::Text(serde_json::to_string(&report)?.into())).await?;
    let message=ws.next().await.context("closed")??;
    let text=message.into_text()?;
    let msg=serde_json::from_str::<Delivery>(&text)?;
    let digest=hash(&serde_json::to_string(&msg.plan)?);
    Ok::<_,anyhow::Error>((msg,digest))
   };
   match timeout(Duration::from_secs(15),exchange).await{
    Ok(Ok((msg,digest)))=>{

     if trial{
      ensure!(msg.accepted_agent==agent_hash&&ledger.current(&digest),"主控已更换目标或配置待同步");
      confirmations+=1;
      if confirmations>=2{save(".agent-receipt",agent_hash.as_bytes())?;return Ok(())}
      sleep(Duration::from_secs(5)).await;
      continue
     }
     if msg.accepted_agent==agent_hash&&Path::new(".bootstrap").exists()&&ledger.current(&digest){
      save(".bootstrap-ok",agent_hash.as_bytes())?;
     }
     if msg.accepted_agent==agent_hash&&Path::new(".agent-attempt").exists(){
      fs::remove_file(".agent-attempt")?;agent_status=agent_update::last_error();
     }
     let p=&msg.plan;
     if rejected!=digest{
      let equal=ledger.current(&digest);
      let result=if equal{Ok(())}else{releases::deploy(&mut ledger,p,digest.clone()).await};
      status=match result{
       Ok(())=>{
        contact=std::time::Instant::now();disconnected=false;
        if !equal{version=releases::tags()?.lines().next().unwrap_or_default().to_owned();}

        if !trial{
         let before=ledger.totals.len();
         let keep=|key:&String|key.split_once('/').is_some_and(|(uid,_)|msg.limits.contains_key(uid));
         ledger.totals.retain(|k,_|keep(k));
         ledger.previous.retain(|k,_|keep(k));
         if before!=ledger.totals.len(){ledger.persist()?}
        }
        let raw=serde_json::to_vec(&msg)?;
        if fs::read("last-delivery.json").ok().as_ref()!=Some(&raw){save("last-delivery.json",&raw)?;}
        if msg.probe_interval==0||!equal{
         if let Some(job)=probe_job.take(){job.abort()}
         sample=probe::Sample::default();
        }
        if msg.probe_interval>=900&&now()-sample.at>=msg.probe_interval as i64&&probe_job.is_none(){
         probe_job=Some(tokio::spawn(probe::sample(p.clone())));
        }
        if !equal||now()>=cert_refresh{certificates=cert_status(p);cert_refresh=now()+3600}
        if equal{
         if let Some(u)=&msg.agent_update{
          if u.sha256==agent_hash{
           agent_status=match agent_update::record_current(u){
            Ok(())=>"运行中".into(),Err(_)=>"版本签名或序号异常，请检查升级公钥".into()
           };
          }else if probe_job.is_none(){
           if let Err(err)=agent_update::consider(u,addr).await{
            agent_status=format!("更新失败：{}",err.to_string().chars().take(110).collect::<String>());
            if Path::new("bin/.agent-before").exists(){return Err(err)}
           }
          }
         }
        }
        rejected.clear();delivery=Some(msg); "已应用".into()
       },
       Err(e)=>{rejected=digest;retry=std::time::Instant::now()+Duration::from_secs(120);eprintln!("apply: {e}");format!("配置失败：{e}")}
      }
     }
    }
    _=>stream=None,
   }
  }
  if Path::new(".apply").exists()||Path::new("bin/.transaction").exists(){anyhow::bail!("上次更新未完成，进入启动恢复")}
  if !trial&&contact.elapsed().as_secs()>=90{
   if !disconnected{if let Some(job)=probe_job.take(){job.abort()}disconnected=true;}
   if let Some(msg)=&delivery{
    let limited=msg.restricted(&ledger.totals,metering);
    let key=hash(&serde_json::to_string(&limited)?);
    if !ledger.current(&key)&&key!=rejected{
     if let Err(e)=ledger.apply(&limited,key.clone(),&releases::tags()?).await{rejected=key;retry=std::time::Instant::now()+Duration::from_secs(120);status=format!("离线策略失败：{e}")}
    }
   }
  }
  sleep(Duration::from_secs(15)).await;
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn single_user_inbound(){
  let mut l=Ledger::default();
  for tag in ["single-abc","ordinary"]{
   l.count("p".into(),Stats{entries:vec![Stat{name:format!("inbound>>>{tag}>>>traffic>>>downlink"),value:42}]});
  }
  assert_eq!(l.totals.len(),1);
  assert_eq!(l.totals["abc/down"],42);
 }
 #[test]fn restart(){
  let mut l=Ledger::default();
  for (pid,n) in [("a",23),("a",23),("b",5)]{l.count(pid.into(),Stats{entries:vec![Stat{name:"user>>>x>>>traffic>>>uplink".into(),value:n}]})}
  assert_eq!(l.totals["x/up"],28)
 }
}
