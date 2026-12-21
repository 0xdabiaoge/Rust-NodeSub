use anyhow::{ensure,Result};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::collections::BTreeMap;
use sha2::{Sha256,Digest};

pub fn hash(s:&str)->String { format!("{:x}",Sha256::digest(s.as_bytes())) }
pub fn id()->String {uuid::Uuid::new_v4().to_string()}
pub fn credential(kind:&str)->String{
 if kind=="tuic"{format!("{}:{}",id(),secret())}else{id()}
}
pub fn parts(key:&str)->(&str,&str){key.split_once(':').unwrap_or((key,key))}
pub fn secret()->String { format!("{}{}",id(),id()).replace("-","") }
pub fn now()->i64 {chrono::Utc::now().timestamp()}
pub type Usage=BTreeMap<String,u64>;

#[derive(Clone,Serialize,Deserialize,Default)]
#[serde(default)]
pub struct Limit {
 pub gib:u32, pub expires:i64, pub monthly:bool, pub disabled:bool
}
impl Limit {
 pub fn active(&self,used:u64)->bool {
  !self.disabled && (self.expires==0 || self.expires>now()) &&
   (self.gib==0 || used < (self.gib as u64)<<30)
 }
}
#[derive(Clone,Serialize,Deserialize)]
pub struct Account {pub name:String,pub key:String}
#[derive(Clone,Serialize,Deserialize,Default)]
#[serde(default)]
pub struct Exit {
 pub raw:Value,pub choices:Vec<String>,pub children:Vec<Exit>,
 pub name:String,pub kind:String,pub host:String,pub port:u16,pub username:String,pub password:String
}
#[derive(Clone,Serialize,Deserialize,Default)]
#[serde(default)]
pub struct Inbound {
 pub name:String,pub kind:String,pub listen:String,pub port:u16,pub host:String,pub public_port:u16,
 pub tls:String,pub sni:String,pub cert:String,pub private_key:String,pub public_key:String,pub sid:String,
 pub transport:String,pub path:String,pub exit:String
}
#[derive(Clone,Serialize,Deserialize,Default)]
pub struct Plan {pub release:String,pub revision:u64,pub stats:u16,pub entries:Vec<(Inbound,Vec<Account>,Exit)>,pub certificates:BTreeMap<String,(String,String)>}
#[derive(Serialize,Deserialize,Default)]
#[serde(default)]
pub struct Report {
 pub agent_hash:String,pub agent_status:String,
 pub low_ports:bool,pub unavailable:Vec<u16>,pub ledger_id:String,pub latency:BTreeMap<String,i64>,pub probe_at:i64,pub checks:BTreeMap<String,bool>,pub status:String,pub arch:String,pub version:String,pub applied:String,pub totals:Usage,pub metering:bool,pub certificates:BTreeMap<String,String>}
#[derive(Clone,Default,Serialize,Deserialize)]
pub struct Lease{
 pub expires:i64,pub ceiling:Option<u64>,pub shared:bool
}
#[derive(Clone,Default,Serialize,Deserialize)]
pub struct Delivery{
 #[serde(default)] pub accepted_agent:String,
 #[serde(default)] pub agent_update:Option<AgentUpdate>,
 #[serde(default)] pub port_pool:Vec<u16>,

 pub probe_interval:u64,pub plan:Plan,pub limits:BTreeMap<String,Lease>,pub pause_shared:bool
}
#[derive(Clone,Serialize,Deserialize)]
pub struct AgentUpdate{
 pub arch:String,pub serial:u64,pub sha256:String,pub signature:Vec<u8>
}
impl AgentUpdate{
 pub fn valid(&self,arch:&str)->bool{
  self.arch==arch&&self.serial>0&&self.sha256.len()==64&&self.sha256.bytes().all(|b|b.is_ascii_hexdigit())&&
    (64..=80).contains(&self.signature.len())
 }
 pub fn signed_text(&self)->String{format!("nodesub-agent-v1 {} {} {}",self.arch,self.serial,self.sha256)}
}
pub fn agent_arch(cpu:&str)->Option<&'static str>{
 match cpu{"x86_64"=>Some("amd64"),"aarch64"=>Some("arm64"),_=>None}
}
impl Delivery{
 pub fn restricted(&self,totals:&Usage,metering:bool)->Plan{
  let mut p=self.plan.clone();
  for (_,accounts,_) in &mut p.entries{
   accounts.retain(|a|{
    let Some(l)=self.limits.get(&a.name)else{return true};
    let amount=|direction:&str|*totals.get(&format!("{}/{direction}",a.name)).unwrap_or(&0);
    (l.expires==0||now()<l.expires)&&!(l.shared&&self.pause_shared)&&
      l.ceiling.is_none_or(|c|amount("up").saturating_add(amount("down"))<c&&(metering||!self.pause_shared))
   })
  }
  p
 }
}
pub fn valid_tag(tag:&str)->bool{
 let Some(s)=tag.strip_prefix('v') else{return false};
 s.split('.').count()==3 && s.split('.').all(|v|!v.is_empty()&&v.len()<=6&&v.bytes().all(|b|b.is_ascii_digit()))
}
impl Exit{
 pub fn validate(&self)->Result<()>{
  if self.kind=="node"{
   ensure!(matches!(self.raw["type"].as_str(),Some("shadowsocks"|"vless"|"vmess"|"hysteria2"|"tuic"|"trojan"|"anytls"|"socks"))&&valid_host(self.raw["server"].as_str().unwrap_or("")),"节点无效");
  }else{ensure!(valid_host(&self.host)&&self.port>0&&matches!(self.kind.as_str(),"http"|"socks"|"https"),"无效出口")}
  Ok(())
 }
 fn entry(&self,tag:&str)->Result<Value>{
  self.validate()?;
  let mut e=if self.kind=="node"{self.raw.clone()}else{
   json!({"type":if self.kind=="https"{"http"}else{self.kind.as_str()},"server":self.host,"server_port":self.port,"username":self.username,"password":self.password})
  };
  e["tag"]=json!(tag);
  if self.kind=="https"{e["tls"]=json!({"enabled":true,"server_name":self.host})}
  Ok(e)
 }
}
pub fn valid_host(host:&str)->bool {
 !host.is_empty() && (host.parse::<std::net::IpAddr>().is_ok() ||
 (host.len()<=253 && host.split('.').all(|s|!s.is_empty() && s.len()<=63 && s.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'))))
}
impl Inbound {
 pub fn validate(&self)->Result<()> {
  ensure!(self.name.len()<=256&&self.path.len()<=2048&&!self.path.chars().any(char::is_control),"名称或路径无效");
  ensure!(self.port>0 && valid_host(&self.host) && self.listen.parse::<std::net::IpAddr>().is_ok(),"地址无效或端口为零");
  ensure!(matches!(self.kind.as_str(),"vmess"|"vless"|"trojan"|"hysteria2"|"tuic"|"anytls"|"shadowsocks"),"协议不支持");
  ensure!(matches!(self.transport.as_str(),""|"ws"|"xhttp") && (self.transport.is_empty()|| (matches!(self.kind.as_str(),"vmess"|"vless"|"trojan") && self.path.starts_with('/'))),"传输方式或路径不匹配");
  ensure!(self.kind!="vmess"||self.transport!="xhttp","VMess 链接暂不支持 XHTTP");
  if self.kind=="shadowsocks" {ensure!(self.tls.is_empty(),"SS 不支持此 TLS 选项");return Ok(())}
  ensure!(valid_host(&self.sni),"请填写 SNI");
  match self.tls.as_str(){
   "tls"=>ensure!(!self.cert.is_empty() && self.cert.len()<=80 && self.cert.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'),"证书别名无效"),
   "reality"=>ensure!(self.kind=="vless" && self.transport!="ws" && self.private_key.len()==43 && self.public_key.len()==43 && self.private_key.bytes().chain(self.public_key.bytes()).all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_')) && self.sid.len()<=16 && self.sid.len()%2==0 && self.sid.bytes().all(|b|b.is_ascii_hexdigit()),"Reality 参数不匹配"),
   _=>anyhow::bail!("需要 TLS 或 Reality")
  }
  Ok(())
 }
 pub fn outbound(&self,a:&Account)->Value {
  let mut v=json!({"type":self.kind,"server":self.host,"server_port":if self.public_port==0{self.port}else{self.public_port}});
  if matches!(self.kind.as_str(),"vmess"|"vless"|"tuic"){v["uuid"]=json!(parts(&a.key).0)}
  if self.kind=="vmess"{v["security"]=json!("auto")}
  if !matches!(self.kind.as_str(),"vless"|"vmess") {v["password"]=json!(parts(&a.key).1)}
  if self.kind=="shadowsocks" {v["method"]=json!("aes-256-gcm")}
  if !self.tls.is_empty(){
   v["tls"]=json!({"enabled":true,"server_name":self.sni});
   if self.tls=="reality" {
    v["tls"]["utls"]=json!({"enabled":true,"fingerprint":"chrome"});
    v["tls"]["reality"]=json!({"enabled":true,"public_key":self.public_key,"short_id":self.sid});
   }
  }
  if !self.transport.is_empty(){v["transport"]=json!({"type":self.transport,"path":self.path});if self.transport=="xhttp"{v["transport"]["mode"]=json!("stream-one")}}
  v
 }
}
pub fn config(plan:&Plan)->Result<Value>{
 let mut ins=vec![];let mut outs=vec![json!({"type":"direct","tag":"local"})];
 let mut rules=vec![];let mut names=vec![];let mut single=vec![];
 for (i,accounts,exit) in &plan.entries {
  i.validate()?;
  if accounts.is_empty(){continue}
  let tag=if i.kind=="shadowsocks"{
   let t=format!("single-{}",accounts[0].name);single.push(t.clone());t
  }else{format!("in-{}",i.port)};
  let mut v=json!({"type":i.kind,"tag":tag,"listen":i.listen,"listen_port":i.port});
  let mut users=vec![];
  for a in accounts{
   if i.kind!="shadowsocks"{names.push(&a.name);}
   let mut user=json!({"name":a.name});
   if matches!(i.kind.as_str(),"vmess"|"vless"|"tuic"){user["uuid"]=json!(parts(&a.key).0)}
   if !matches!(i.kind.as_str(),"vless"|"vmess"){user["password"]=json!(parts(&a.key).1)}
   users.push(user);
  }
  if i.kind=="shadowsocks" {
   ensure!(accounts.len()==1,"SS 单用户入站");
   v["method"]=json!("aes-256-gcm"); v["password"]=json!(accounts[0].key);
  }else{v["users"]=json!(users)}
  if i.tls=="tls"{
   v["tls"]=json!({"enabled":true,"server_name":i.sni,"certificate_path":format!("/opt/rust-nodesub/certs/{}.crt",i.cert),"key_path":format!("/opt/rust-nodesub/certs/{}.key",i.cert)});
  }else if i.tls=="reality"{
   v["tls"]=json!({"enabled":true,"server_name":i.sni,"reality":{"enabled":true,"handshake":{"server":i.sni,"server_port":443},"private_key":i.private_key,"short_id":[i.sid]}});
  }
  if !i.transport.is_empty(){
   v["transport"]=json!({"type":i.transport,"path":i.path});
   if i.transport=="xhttp"{v["transport"]["mode"]=json!("auto")}
  }
  if !exit.kind.is_empty(){
   let out=format!("out-{}",i.port);
   if exit.kind=="pool"{
    ensure!(exit.children.len()>=2,"出口池不完整");
    let mut children=Vec::new();
    for (index,child) in exit.children.iter().enumerate(){
     let t=format!("{out}-{index}");outs.push(child.entry(&t)?);children.push(t);
    }
    outs.push(json!({"type":"urltest","tag":out,"outbounds":children,"interval":"5m","tolerance":80}));
   }else{outs.push(exit.entry(&out)?)}
   rules.push(json!({"inbound":[tag],"action":"route","outbound":out}));
  }
  ins.push(v);
 }
 let mut cfg=json!({"log":{"level":"warn"},"inbounds":ins,"outbounds":outs,"route":{"rules":rules,"final":"local"}});
 if plan.stats!=0{
  cfg["experimental"]=json!({"v2ray_api":{"listen":format!("127.0.0.1:{}",plan.stats),"stats":{"enabled":true,"users":names,"inbounds":single}}});
 }
 Ok(cfg)
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn signed_agent_release(){
  let u=AgentUpdate{arch:"amd64".into(),serial:42,sha256:"a".repeat(64),signature:vec![0;70]};
  assert!(u.valid(agent_arch("x86_64").unwrap()));
  assert!(!u.valid(agent_arch("aarch64").unwrap()));
  assert_eq!(u.signed_text(),format!("nodesub-agent-v1 amd64 42 {}",u.sha256));
  let mut msg=serde_json::to_value(Delivery::default()).unwrap();
  msg.as_object_mut().unwrap().remove("agent_update");
  msg.as_object_mut().unwrap().remove("accepted_agent");
  assert!(serde_json::from_value::<Delivery>(msg).unwrap().agent_update.is_none());
 }
 #[test] fn quota_boundary(){let q=Limit{gib:1,..Default::default()};assert!(q.active((1<<30)-1));assert!(!q.active(1<<30));}
 #[test] fn no_private_export(){
  let i=Inbound{kind:"vless".into(),tls:"reality".into(),private_key:"PRIVATE".into(),..Default::default()};
  let x=i.outbound(&Account{name:"user".into(),key:id()});assert!(!x.to_string().contains("PRIVATE"));
 }
 #[test] fn no_path_escape(){let i=Inbound{kind:"trojan".into(),listen:"::".into(),port:4343,host:"a.example".into(),sni:"a.example".into(),tls:"tls".into(),cert:"../a".into(),..Default::default()};assert!(i.validate().is_err());}
}
