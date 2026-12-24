use anyhow::{ensure,Result};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::collections::BTreeMap;
use sha2::{Sha256,Digest};

pub mod cores;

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
 pub transport:String,pub path:String,pub exit:String,
 /// Port-forward target (kind == "forward")
 pub forward_host:String, pub forward_port:u16, pub network:String,
}
#[derive(Clone,Serialize,Deserialize,Default)]
#[serde(default)]
pub struct Plan {
 pub release:String,
 pub revision:u64,
 pub stats:u16,
 pub entries:Vec<(Inbound,Vec<Account>,Exit)>,
 pub certificates:BTreeMap<String,(String,String)>,
 /// Active proxy core on the machine: biao-box | sing-box | xray
 pub core:String,
}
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
    let used=if metering{amount("up")+amount("down")}else if let Some(ceiling)=l.ceiling{ceiling.saturating_add(1)}else{0};
    !l.shared&& (l.expires==0||l.expires>now()) && l.ceiling.map(|c|used<=c).unwrap_or(true)
     || (l.shared && !self.pause_shared && (l.expires==0||l.expires>now()) && l.ceiling.map(|c|used<=c).unwrap_or(true))
   });
  }
  p
 }
}
pub fn valid_tag(tag:&str)->bool{
 let Some(s)=tag.strip_prefix('v') else{return false};
 // Allow Xray-style date tags: v26.12.22 (still 3 numeric parts)
 s.split('.').count()==3 && s.split('.').all(|v|!v.is_empty()&&v.len()<=6&&v.bytes().all(|b|b.is_ascii_digit()))
}
impl Exit{
 pub fn validate(&self)->Result<()>{
  if matches!(self.kind.as_str(),"pool"|"chain"){
   ensure!(!self.children.is_empty(),"出口池或链式中转缺少子节点");
   for child in &self.children{child.validate_leaf()?;}
   return Ok(())
  }
  self.validate_leaf()
 }
 fn validate_leaf(&self)->Result<()>{
  if self.kind=="node"{
   ensure!(matches!(self.raw["type"].as_str(),Some("shadowsocks"|"vless"|"vmess"|"hysteria2"|"tuic"|"trojan"|"anytls"|"socks"))&&valid_host(self.raw["server"].as_str().unwrap_or("")),"节点无效");
  }else{ensure!(valid_host(&self.host)&&self.port>0&&matches!(self.kind.as_str(),"http"|"socks"|"https"),"无效出口")}
  Ok(())
 }
 pub fn entry(&self,tag:&str)->Result<Value>{
  self.validate_leaf()?;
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
 /// Backward-compatible validate assuming Biao-Box core.
 pub fn validate(&self)->Result<()> {
  self.validate_for(cores::CORE_BIAO)
 }
 pub fn validate_for(&self,core:&str)->Result<()> {
  cores::validate_inbound(core,self)
 }
 pub fn outbound(&self,a:&Account)->Value {
  if self.kind=="forward"{
   return json!({"type":"direct","override_address":self.forward_host,"override_port":self.forward_port});
  }
  let mut v=json!({"type":self.kind,"server":self.host,"server_port":if self.public_port==0{self.port}else{self.public_port}});
  if matches!(self.kind.as_str(),"vmess"|"vless"|"tuic"){v["uuid"]=json!(parts(&a.key).0)}
  if self.kind=="vmess"{v["security"]=json!("aes-128-gcm")}
  if !matches!(self.kind.as_str(),"vless"|"vmess") {v["password"]=json!(parts(&a.key).1)}
  if self.kind=="shadowsocks" {v["method"]=json!("aes-256-gcm")}
  if !self.tls.is_empty(){
   v["tls"]=json!({"enabled":true,"server_name":self.sni});
   if self.tls=="reality" {
    v["tls"]["utls"]=json!({"enabled":true,"fingerprint":"chrome"});
    v["tls"]["reality"]=json!({"enabled":true,"public_key":self.public_key,"short_id":self.sid});
   }
  }
  if !self.transport.is_empty(){
   let mut t=json!({"type":self.transport});
   if matches!(self.transport.as_str(),"ws"|"http"|"httpupgrade"|"xhttp") {
    t["path"]=json!(self.path);
   }
   if self.transport=="http" {
    let host=if self.sni.is_empty(){self.host.clone()}else{self.sni.clone()};
    t["host"]=json!([host]);
   }
   if self.transport=="xhttp"{t["mode"]=json!("stream-one")}
   if self.transport=="grpc"{t["service_name"]=json!(self.path.trim_start_matches('/'));}
   v["transport"]=t;
  }
  if self.kind=="hysteria" {
   // sing-box hysteria (v1) uses auth_str, not password
   if let Some(obj)=v.as_object_mut(){ obj.remove("password"); }
   v["auth_str"]=json!(parts(&a.key).1);
   v["up_mbps"]=json!(100);
   v["down_mbps"]=json!(100);
  }
  if self.kind=="hysteria2" {
   v["up_mbps"]=json!(100);
   v["down_mbps"]=json!(100);
  }
  v
 }
}
pub fn config(plan:&Plan)->Result<Value>{
 let core=if plan.core.is_empty(){cores::CORE_BIAO}else{plan.core.as_str()};
 cores::build_config(core,plan)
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
 #[test] fn xray_tag_valid(){assert!(valid_tag("v26.12.22"));assert!(valid_tag("v1.14.11"));assert!(!valid_tag("1.14.11"));}
 #[test] fn forward_rejects_tls(){
  let i=Inbound{kind:"forward".into(),listen:"127.0.0.1".into(),port:9,host:"127.0.0.1".into(),forward_host:"1.1.1.1".into(),forward_port:443,tls:"tls".into(),..Default::default()};
  assert!(i.validate_for(cores::CORE_SING).is_err());
 }
}
