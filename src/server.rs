use nodesub::*;
use anyhow::{ensure,Context};
use axum::{Router,extract::{State,Path,Query,ws::{WebSocketUpgrade,Message}},response::{Response,IntoResponse,Html},http::{HeaderMap,StatusCode},routing::{get,post},Json};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use aes_gcm::{Aes256Gcm,KeyInit,aead::{Aead,AeadCore,OsRng}};
use base64::{Engine,engine::general_purpose::STANDARD};
use std::{collections::BTreeMap,sync::{Arc,Mutex},env,time::Duration};
use rusqlite::Connection;
use subtle::ConstantTimeEq;
type Map<T>=BTreeMap<String,T>;
type Shared=Arc<Mutex<App>>;
mod sources;
mod maintenance;
mod codec;
mod catalog;
mod cache;
mod profile;
mod manage;
mod notify;
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
struct Machine{
 agent_hash:String,agent_status:String,agent_target:String,
 mappings:String,low_ports:bool,unavailable:Vec<u16>,
 receipts:Map<String>,pending:Map<String>,pending_hash:String,ledger_id:String,
 ever_applied:bool,probe_interval:u64,latency:Map<i64>,probe_at:i64,pause_shared:bool,release:String,previous_release:Option<String>,failures:Usage,checks:Map<bool>,
 core:String,
 revision:u64,
 certificates:Map<String>,
 name:String,host:String,pool:String,stats:u16,
 #[serde(rename="authHash")] auth:String,ticket:String,until:i64,
 seen:i64,status:String,version:String,arch:String,applied:String,metering:bool,blocked:bool
}
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
struct Member{selected:Vec<String>,name:String,limit:Limit,token:String,external:Vec<String>}
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
struct Listener{server:String,#[serde(flatten)] i:Inbound}
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
struct Grant{listener:String,member:String,key:String,limit:Limit,up:u64,down:u64,base:u64}
impl Grant{fn used(&self)->u64{(self.up+self.down).saturating_sub(self.base)}}
#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default)]
struct Data{
 overrides:Map<catalog::Override>,ops:manage::Ops,
 archived:Usage,
 certificates:Map<(String,String,String)>,
 machines:Map<Machine>,members:Map<Member>,listeners:Map<Listener>,grants:Map<Grant>,exits:Map<Exit>,sources:Map<Value>,
 counters:Usage,month:String,member_base:Usage
}
struct App{db:Connection,cipher:Aes256Gcm,data:Data,admin:String,origin:String}
impl App{
 fn change<T>(&mut self,f:impl FnOnce(&mut Data)->anyhow::Result<T>)->anyhow::Result<T>{
  let mut d=self.data.clone(); d.roll();
  let result=f(&mut d)?;
  let nonce=Aes256Gcm::generate_nonce(&mut OsRng);
  let snapshot=serde_json::to_vec(&d)?;
  ensure!(snapshot.len()<=63*1024*1024,"状态超出备份容量，请减少历史来源或清理数据");
  let bytes=self.cipher.encrypt(&nonce,snapshot.as_slice()).map_err(|_|anyhow::anyhow!("加密失败"))?;
  self.db.execute("INSERT OR REPLACE INTO state VALUES (1,?,?)",rusqlite::params![nonce.as_slice(),bytes])?;
  self.data=d;Ok(result)
 }
 fn allowed(&self,h:&HeaderMap)->bool{
  h.get("authorization").and_then(|s|s.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).is_some_and(|s|bool::from(hash(s).as_bytes().ct_eq(self.admin.as_bytes())))
 }
}
fn ports(s:&str)->anyhow::Result<Vec<u16>>{
 ensure!(s.len()<=4096,"端口池文本过长");
 let mut v=std::collections::BTreeSet::new();
 for part in s.split(',').map(str::trim){
  let (a,b)=part.split_once('-').unwrap_or((part,part));let a:u16=a.parse()?;let b:u16=b.parse()?;
  ensure!(a>0 && a<=b,"端口池格式错误");v.extend(a..=b);
 }
 Ok(v.into_iter().collect())
}
fn mappings(pool:&[u16],raw:&str)->anyhow::Result<BTreeMap<u16,u16>>{
 ensure!(raw.len()<=4096,"映射文本太长");
 let mut result=BTreeMap::new();let mut used=std::collections::BTreeSet::new();
 for item in raw.split(',').map(str::trim).filter(|s|!s.is_empty()){
  let (left,right)=item.split_once('=').context("端口映射格式应为 内部端口=外部端口")?;
  let inner=ports(left)?;let outer=ports(right)?;
  ensure!(inner.len()==outer.len(),"内外端口范围长度不一致");
  for (a,b) in inner.into_iter().zip(outer){
   ensure!(pool.binary_search(&a).is_ok()&&result.insert(a,b).is_none()&&used.insert(b),"映射端口重复或超出端口池");
  }
 }
 Ok(result)
}
impl Data{
 fn total(&self,m:&str)->u64{self.grants.values().filter(|g|g.member==m).fold(self.archived.get(m).copied().unwrap_or_default(),|n,g|n.saturating_add(g.up).saturating_add(g.down))}
 fn usage(&self,m:&str)->u64{self.total(m).saturating_sub(*self.member_base.get(m).unwrap_or(&0))}
 fn roll(&mut self){
  let month=chrono::Utc::now().format("%Y-%m").to_string();
  if self.month!=month{
   for (k,m) in &self.members {if m.limit.monthly{let n=self.total(k);self.member_base.insert(k.clone(),n);}}
   for g in self.grants.values_mut(){if g.limit.monthly{g.base=g.up+g.down}}
   self.month=month;
  }
 }
 fn active(&self,g:&Grant)->bool{
  g.limit.active(g.used()) && self.members.get(&g.member).is_some_and(|m|m.limit.active(self.usage(&g.member)))
 }
 fn plan(&self,s:&str)->anyhow::Result<Plan>{
  let machine=&self.machines[s];
  let core=if machine.core.is_empty(){cores::CORE_BIAO.to_string()}else{machine.core.clone()};
  ensure!(cores::valid_core(&core),"核心类型无效");
  let mut p=Plan{release:machine.release.clone(),stats:machine.stats,revision:machine.revision,core:core.clone(),..Default::default()};
  for (k,l) in &self.listeners{
   if l.server!=s{continue}
   let users:Vec<Account>=self.grants.iter().filter(|(_,g)|g.listener==*k && self.active(g)).map(|(key,g)|Account{name:key.clone(),key:g.key.clone()}).collect();
   let mut e=if l.i.exit.is_empty(){Exit::default()}else{self.exits.get(&l.i.exit).context("出口不存在")?.clone()};
   if matches!(e.kind.as_str(),"pool"|"chain"){
    e.children=e.choices.iter().map(|k|self.exits.get(k).cloned().context("出口池或链式成员失效")).collect::<anyhow::Result<Vec<_>>>()?;
   }
   let mut input=l.i.clone();
   // Idle listeners incompatible with the selected core are omitted from the
   // plan so leftover test inbounds cannot brick a core switch. Listeners
   // with active grants still fail validation.
   if let Err(err)=input.validate_for(&core){
    if users.is_empty(){continue;}
    return Err(err);
   }
   if input.tls=="tls"{
    if let Some((owner,cert,key))=self.certificates.get(&input.cert){
     ensure!(owner==s,"证书不属于该服务器");
     p.certificates.insert(input.cert.clone(),(cert.clone(),key.clone()));
    }
   }
   p.entries.push((input,users,e));
  }
  config(&p)?;Ok(p)
 }
 fn delivery(&self,s:&str)->anyhow::Result<Delivery>{
  let mut msg=Delivery{port_pool:ports(&self.machines[s].pool)?,probe_interval:self.machines[s].probe_interval,plan:self.plan(s)?,pause_shared:self.machines[s].pause_shared,..Default::default()};
  for (uid,g) in &self.grants{
   if self.listeners[&g.listener].server!=s{continue}
   let owner=&self.members[&g.member].limit;
   let expires=[owner.expires,g.limit.expires].into_iter().filter(|x|*x>0).min().unwrap_or(0);
   let local= |dir:&str|self.counters.get(&format!("{uid}/{dir}")).copied().unwrap_or_default();
   let ceiling=(g.limit.gib!=0).then(||local("up").saturating_add(local("down")).saturating_add(((g.limit.gib as u64)<<30).saturating_sub(g.used())));
   msg.limits.insert(uid.clone(),Lease{expires,ceiling,shared:owner.gib!=0});
  }
  Ok(msg)
 }
 fn fingerprint(&self,g:&Grant)->String{
  let l=&self.listeners[&g.listener];
  let e=self.exits.get(&l.i.exit);
  let children=e.map(|e|e.choices.iter().map(|x|self.exits.get(x)).collect::<Vec<_>>());
  hash(&serde_json::to_string(&(l,&g.key,e,children)).unwrap())
 }
 fn confirmed(&self,uid:&str,g:&Grant)->bool{
  let a=&self.machines[&self.listeners[&g.listener].server];
  !a.blocked&&!a.applied.is_empty()&&a.receipts.get(uid).is_some_and(|x|*x==self.fingerprint(g))
 }
 fn reply(&mut self,s:&str,r:Report)->anyhow::Result<String>{
  self.report(s,r)?;
  let mut msg=self.delivery(s)?;
  let machine=self.machines.get_mut(s).unwrap();
  let target=agent_arch(&machine.arch).and_then(|arch|{
   let raw=std::fs::read(format!("/artifacts/update-{arch}.json")).ok()?;
   serde_json::from_slice::<AgentUpdate>(&raw).ok().filter(|v|v.valid(arch))
  });
  machine.agent_target=target.as_ref().map(|v|v.sha256.clone()).unwrap_or_default();
  if !machine.agent_hash.is_empty()&&machine.agent_target==machine.agent_hash{
   msg.accepted_agent=machine.agent_hash.clone();
  }
  msg.agent_update=target.filter(|_|!machine.agent_hash.is_empty());
  let digest=hash(&serde_json::to_string(&msg.plan)?);
  let pending=msg.plan.entries.iter().flat_map(|(_,accounts,_)|accounts).map(|a|
   (a.name.clone(),self.fingerprint(&self.grants[&a.name]))).collect();
  let m=self.machines.get_mut(s).unwrap();
  m.pending=pending;m.pending_hash=digest;
  Ok(serde_json::to_string(&msg)?)
 }
 fn allocate(&self,server:&str,skip:&str,requested:u16,public:u16)->anyhow::Result<(u16,u16)>{
  let a=self.machines.get(server).context("服务器不存在")?;
  let mut pool=ports(&a.pool)?;
  let rules=mappings(&pool,&a.mappings)?;
  let mut used:std::collections::HashSet<_>=a.unavailable.iter().copied().collect();
  if let Some(old)=self.listeners.get(skip){used.remove(&old.i.port);}
  used.extend(self.listeners.iter().filter(|(k,l)|k.as_str()!=skip&&l.server==server).map(|(_,l)|l.i.port));
  pool.retain(|&p|(requested==0||requested==p)&&(p>=1024||a.low_ports||requested!=0)&&p!=a.stats&&!used.contains(&p));
  ensure!(!pool.is_empty(),"端口已占用、超出范围或没有可用端口");
  let port=pool[uuid::Uuid::new_v4().as_u128() as usize%pool.len()];
  Ok((port,if public==0{rules.get(&port).copied().unwrap_or(0)}else{public}))
 }
 fn grant(&mut self,l:&str,m:&str)->anyhow::Result<()>{
  let listener=self.listeners.get(l).context("入站不存在")?;
  ensure!(self.members.contains_key(m),"成员不存在");
  ensure!(!self.grants.values().any(|g|g.listener==l && (g.member==m || listener.i.kind=="shadowsocks")),"重复授权或 SS 单用户限制");
  self.grants.insert(id(),Grant{listener:l.into(),member:m.into(),key:credential(&listener.i.kind),..Default::default()});Ok(())
 }
 fn report(&mut self,s:&str,r:Report)->anyhow::Result<()>{
  ensure!(r.unavailable.len()<=65535&&r.latency.len()<=10000&&r.certificates.len()<=10000,"上报过大");
  ensure!(r.totals.len()<=20000 && r.checks.keys().chain(r.latency.keys()).all(|k|k.parse::<u16>().is_ok())
   &&r.certificates.iter().all(|(k,v)|k.len()<=80&&v.len()<=512)
   &&r.agent_hash.bytes().chain(r.applied.bytes()).all(|b|b.is_ascii_hexdigit()),"无效状态字段");
  let machine=self.machines.get_mut(s).context("已删除")?;
  ensure!(!machine.blocked,"已撤销");
  if !r.applied.is_empty()&&r.applied==machine.pending_hash{
   machine.receipts=machine.pending.clone();
  }else if r.applied!=machine.applied{machine.receipts.clear();}
  ensure!(r.ledger_id.is_empty()||uuid::Uuid::parse_str(&r.ledger_id).is_ok(),"账本编号错误");
  if !machine.ledger_id.is_empty()&&machine.ledger_id!=r.ledger_id{
   ensure!(machine.seen==0,"账本变化，请检查被控机并重新绑定");
   for (uid,g) in &self.grants{
    if self.listeners[&g.listener].server==s{
     for direction in ["up","down"]{self.counters.remove(&format!("{uid}/{direction}"));}
    }
   }
  }
  machine.ledger_id=r.ledger_id;
  ensure!(r.agent_hash.len()<=64&&r.agent_status.len()<512,"Agent 版本字段异常");
  machine.agent_hash=r.agent_hash;machine.agent_status=r.agent_status;
  ensure!(r.applied.len()<=64&&r.status.len()<1024&&r.version.len()<256&&r.arch.len()<80&&r.checks.len()<=10000,"上报过大");
  if r.status!=machine.status{

   self.ops.alerts.insert(0,json!({"at":now(),"machine":machine.name,"message":r.status}));
   self.ops.alerts.truncate(100);
  }
  machine.failures.retain(|key,_|r.checks.contains_key(key));
  for (key,ok) in &r.checks{
   let failures=machine.failures.entry(key.clone()).or_default();
   *failures=if *ok{0}else{failures.saturating_add(1)};
  }
  machine.unavailable=r.unavailable;machine.low_ports=r.low_ports;
  machine.checks=r.checks;
  machine.latency=r.latency;machine.probe_at=r.probe_at;
  machine.certificates=r.certificates;
  machine.seen=now();machine.status=r.status;machine.arch=r.arch;machine.version=r.version;machine.ever_applied|=!r.applied.is_empty();machine.applied=r.applied;machine.metering=r.metering;
  for (key,n) in r.totals{
   let Some((uid,dir))=key.split_once('/') else{continue};
   let Some(g)=self.grants.get_mut(uid) else{continue};
   if !self.listeners.get(&g.listener).is_some_and(|l|l.server==s){continue}
   if !matches!(dir,"up"|"down"){continue}
   let prev=self.counters.entry(key.clone()).or_default();
   let delta=n.saturating_sub(*prev);ensure!(n<(1u64<<50)&&delta<(1u64<<50),"异常计数");
   if dir=="up"{g.up=g.up.checked_add(delta).context("上传计数溢出")?}else{g.down=g.down.checked_add(delta).context("下载计数溢出")?}
   ensure!(g.up.checked_add(g.down).is_some(),"合计流量溢出");
   *prev=(*prev).max(n);
  } self.record();Ok(())
 }
 fn action(&mut self,v:Value)->anyhow::Result<Value>{
  let key=v["id"].as_str().unwrap_or_default();
  ensure!(key.is_empty()||uuid::Uuid::parse_str(key).is_ok(),"记录编号无效");
  let val=v["data"].clone();let new=id();
  if let Some(name)=val["name"].as_str(){ensure!(name.len()<=256&&!name.chars().any(char::is_control),"名称过长或包含控制字符")}
  let m=v["member"].as_str().unwrap_or_default();
  match v["op"].as_str().unwrap_or_default(){
   "cert"=>{
    let s=val["server"].as_str().context("服务器")?;
    ensure!(self.machines.contains_key(s),"无效服务器");
    let cert=val["pem"].as_str().context("证书")?.trim();
    let private=val["private"].as_str().context("私钥")?.trim();
    ensure!(cert.starts_with("-----BEGIN CERTIFICATE-----")&&private.contains("PRIVATE KEY-----")&&private.starts_with("-----BEGIN ")&&private.len()+cert.len()<64000,"需要 PEM 证书和未加密私钥");
    let alias=format!("ns_{}",hash(&format!("{s}:{cert}:{private}")));
    self.certificates.insert(alias.clone(),(s.into(),cert.into(),private.into()));
    return Ok(json!({"alias":alias}))
   }
   "machine"=>{
    let name=val["name"].as_str().context("名称")?.to_owned();
    let host=val["host"].as_str().context("地址")?.to_owned();ensure!(valid_host(&host),"发布地址无效");
    let pool=val["pool"].as_str().context("端口池")?.to_owned();ports(&pool)?;
    let stats:u16=serde_json::from_value(val["stats"].clone())?;ensure!(stats==0||stats>=1024,"统计端口无效");
    let mapping=val["mappings"].as_str().unwrap_or("").to_string();mappings(&ports(&pool)?,&mapping)?;
    let core=val["core"].as_str().unwrap_or(cores::CORE_BIAO).to_string();
    ensure!(cores::valid_core(&core),"核心类型无效");
    let release=val["release"].as_str().unwrap_or(cores::default_release(&core)).to_string();
    ensure!(valid_tag(&release),"核心版本无效");
    self.machines.insert(new.clone(),Machine{name,host,pool,stats,mappings:mapping,core,release,..Default::default()});
   }
   "retry"=>self.machines.get_mut(key).context("服务器不存在")?.revision+=1,
   "ticket"=>{
    let machine=self.machines.get_mut(key).context("服务器不存在")?;
    ensure!(machine.auth.is_empty(),"先撤销原绑定");let ticket=secret();machine.ticket=hash(&ticket);machine.until=now()+1800;
    machine.applied.clear();machine.seen=0;machine.status="等待注册".into();
    return Ok(json!({"ticket":ticket}))
   }
   "revoke"=>{let a=self.machines.get_mut(key).context("服务器不存在")?;a.blocked=true;a.auth.clear();a.ticket.clear();a.seen=0;a.applied.clear();a.metering=false;a.status="已撤销".into();}
   "member"=>{let mut x=Member{name:val["name"].as_str().unwrap_or("").into(),..Default::default()};ensure!(!x.name.trim().is_empty(),"请输入成员名称");x.token=secret();self.members.insert(new.clone(),x);}
   "rotate"=>self.members.get_mut(key).context("成员不存在")?.token=secret(),
   op @ ("override"|"clearOverride"|"hide"|"unhide"|"collect"|"uncollect")=>self.catalog_edit(op,key,&val)?,
   "external"=>{
    let ids:Vec<String>=serde_json::from_value(val)?;
    ensure!(ids.iter().all(|k|self.sources.contains_key(k)),"来源不存在");
    self.members.get_mut(key).context("成员不存在")?.external=ids;
   }
   "source"|"editSource"=>{
    let prior=if key.is_empty(){None}else{Some(self.sources.get(key).context("来源不存在")?)};
    let link=val["url"].as_str().unwrap_or("").trim();
    let lines=if link.is_empty(){sources::parse(val["text"].as_str().unwrap_or(""))?}else{sources::allowed(link)?;vec![]};
    let mut src=prior.cloned().unwrap_or_else(||json!({"lines":[],"count":0}));
    src["url"]=json!(link);src["name"]=val["name"].clone();src["next"]=json!(0);src["generation"]=json!(id());src["pending"]=Value::Null;
    if link.is_empty(){sources::commit(&mut src,json!(lines));src["status"]=json!("手动")}else{src["status"]=json!("等待同步")}
    ensure!(src["name"].as_str().is_some_and(|n|!n.trim().is_empty()),"请输入来源名称");
    self.sources.insert(if key.is_empty(){new.clone()}else{key.into()},src);
   }
   "sync"=>{let src=self.sources.get_mut(key).context("来源不存在")?;src["next"]=json!(0);src["status"]=json!("等待同步");}
   "accept"=>{let src=self.sources.get_mut(key).context("来源不存在")?;ensure!(src["pending"].is_array(),"无候选版本");let next=src["pending"].take();sources::commit(src,next);}
   "restore"=>{let src=self.sources.get_mut(key).context("来源不存在")?;ensure!(src["previous"].is_array(),"无历史版本");let prev=src["previous"].take();sources::commit(src,prev);}
   "machineSettings"=>{
    let pool=val["pool"].as_str().context("端口池")?.to_owned();ports(&pool)?;
    let stats:u16=serde_json::from_value(val["stats"].clone())?;
    ensure!(stats==0||stats>=1024&&!self.listeners.values().any(|l|l.server==key&&l.i.port==stats),"统计端口冲突");
    let mapping=val["mappings"].as_str().unwrap_or("").to_string();mappings(&ports(&pool)?,&mapping)?;
    let a=self.machines.get_mut(key).context("服务器不存在")?;a.mappings=mapping;a.pool=pool;a.stats=stats;a.pause_shared=val["pause_shared"]=="on";
    let interval=val["probe_interval"].as_u64().unwrap_or(0);
    ensure!(interval==0||(900..=604800).contains(&interval),"探测间隔至少 900 秒");a.probe_interval=interval;
   }
   "remove"=>{
    if self.listeners.contains_key(key){
     ensure!(!self.grants.values().any(|g|g.listener==key&&!g.limit.disabled),"先停用全部关联凭据");
     let l=&self.listeners[key];
     let server=l.server.clone();
     let a=&self.machines[&server];
     ensure!((!a.ever_applied&&a.seen==0&&!a.blocked) || (!a.blocked&&a.seen>now()-60 && a.applied==hash(&serde_json::to_string(&self.plan(&server)?)?)),"请等待 Agent 确认停用");
     for g in self.grants.values().filter(|g|g.listener==key){*self.archived.entry(g.member.clone()).or_default()+=g.up+g.down;}
     for (uid,g) in &self.grants{
      if g.listener==key{for dir in ["up","down"]{self.counters.remove(&format!("{uid}/{dir}"));}}
     }
     self.grants.retain(|_,g|g.listener!=key);self.listeners.remove(key);self.ops.previous.remove(key);
     if let Some(m)=self.machines.get_mut(&server){m.revision=m.revision.saturating_add(1);}
    }else if self.sources.contains_key(key){
     ensure!(!self.members.values().any(|m|m.external.iter().any(|k|k==key)),"请先解除成员关联");
     self.sources.remove(key);
    }else if self.exits.contains_key(key){
     ensure!(!self.exits.values().any(|e|e.choices.iter().any(|c|c==key))&&!self.listeners.values().any(|l|l.i.exit==key),"出口正在使用");
     self.exits.remove(key);
    }else{anyhow::bail!("无效对象")}
   }
   "port"=>{
    let l=self.listeners.get(key).context("入站不存在")?;
    let port:u16=serde_json::from_value(val["port"].clone())?;
    let (port,public)=self.allocate(&l.server,key,port,serde_json::from_value(val["public_port"].clone())?)?;
    let l=self.listeners.get_mut(key).unwrap();l.i.port=port;l.i.public_port=public;
   }
   "exit"=>{let mut e:Exit=serde_json::from_value(val)?;e.raw=Value::Null;e.children.clear();
    if matches!(e.kind.as_str(),"pool"|"chain"){
     ensure!(!e.choices.is_empty(),"请选择出口成员");
     ensure!(e.choices.iter().all(|c|self.exits.contains_key(c)),"出口成员不存在");
    }else{
     e.choices.clear();
     ensure!(valid_host(&e.host)&&e.port>0&&matches!(e.kind.as_str(),"http"|"https"|"socks"),"出口无效");
    }
    e.validate()?;self.exits.insert(new.clone(),e);}
   "listener"=>{
    let mut l:Listener=serde_json::from_value(val)?;
    let a=self.machines.get(&l.server).context("服务器不存在")?;
    let core=if a.core.is_empty(){cores::CORE_BIAO.to_string()}else{a.core.clone()};
    if l.i.host.is_empty(){l.i.host=a.host.clone()}
    if l.i.kind=="forward"{
     ensure!(l.i.forward_port>0 && valid_host(&l.i.forward_host),"端口转发目标无效");
     // Forward entries are not member credentials; skip grant later.
    }
    (l.i.port,l.i.public_port)=self.allocate(&l.server,"",l.i.port,l.i.public_port)?;
    l.i.validate_for(&core)?;let s=l.server.clone();
    let is_forward=l.i.kind=="forward";
    self.listeners.insert(new.clone(),l);
    if !is_forward && !m.is_empty(){self.grant(&new,m)?;}
    self.plan(&s)?;
   }
   "grant"=>{self.grant(key,m)?;}
   "route"=>{let exit=val.as_str().context("出口")?;ensure!(exit.is_empty()||self.exits.contains_key(exit),"出口不存在");self.listeners.get_mut(key).context("入站不存在")?.i.exit=exit.into();}
   "reset"=>{if let Some(g)=self.grants.get_mut(key){g.base=g.up+g.down}else{ensure!(self.members.contains_key(key),"成员不存在");let n=self.total(key);self.member_base.insert(key.into(),n);}}
   "limit"=>{
    let limit:Limit=serde_json::from_value(val)?;
    if let Some(g)=self.grants.get_mut(key){g.limit=limit}else{self.members.get_mut(key).context("成员不存在")?.limit=limit}
   }
   "renew"=>{let g=self.grants.get_mut(key).context("凭据不存在")?;g.key=credential(&self.listeners[&g.listener].i.kind);}
   "certRef"=>{
    let l=self.listeners.get_mut(key).context("入站不存在")?;
    ensure!(l.i.tls=="tls","仅标准 TLS 入站可更换证书");
    l.i.cert=val["cert"].as_str().context("别名")?.to_owned();l.i.validate()?;
    let server=l.server.clone();self.plan(&server)?;
   }
   "setCore"=>{
    let m=self.machines.get_mut(key).context("服务器不存在")?;
    let core=val["core"].as_str().context("核心")?.to_string();
    ensure!(cores::valid_core(&core),"核心类型无效");
    let release=val["release"].as_str().unwrap_or(cores::default_release(&core)).to_string();
    ensure!(valid_tag(&release),"核心版本无效");
    // Changing core bumps revision so agents re-apply.
    m.core=core;m.release=release;m.revision=m.revision.saturating_add(1);m.applied.clear();
   }
   op @ ("exitPool"|"exitChain")=>{
    let name=val["name"].as_str().context("名称")?.to_string();
    let kind=if op=="exitPool"{"pool"}else{"chain"};
    let choices:Vec<String>=serde_json::from_value(val["choices"].clone()).unwrap_or_default();
    ensure!(choices.len()>=(if kind=="pool"{2}else{1}),"请选择出口成员");
    ensure!(choices.iter().all(|c|self.exits.contains_key(c)),"出口成员不存在");
    ensure!(choices.iter().all(|c|!matches!(self.exits[c].kind.as_str(),"pool"|"chain")),"不能嵌套池或链");
    self.exits.insert(new.clone(),Exit{name,kind:kind.into(),choices,..Default::default()});
   }
   op=>return self.manage(op,key,val)
  } Ok(json!({"id":new}))
 }
}
async fn protect_admin(State(app):State<Shared>,req:axum::extract::Request,next:axum::middleware::Next)->Response{
 if req.uri().path().starts_with("/api/"){
  let headers=req.headers();
  if headers.get("sec-fetch-site").is_some_and(|v|v!="same-origin"&&v!="none") ||
   !app.lock().unwrap().allowed(headers){return denied()}
 }
 next.run(req).await
}
fn denied()->Response{StatusCode::UNAUTHORIZED.into_response()}
async fn matrix(State(app):State<Shared>,h:HeaderMap,Path(core):Path<String>)->Response{
 if !app.lock().unwrap().allowed(&h){return denied()}
 if !cores::valid_core(&core){return (StatusCode::BAD_REQUEST,"未知核心").into_response()}
 Json(cores::matrix_json(&core)).into_response()
}
async fn state(State(app):State<Shared>,h:HeaderMap)->Response{
 let a=app.lock().unwrap();if !a.allowed(&h){return denied()}
 let mut data=json!(&a.data);data.as_object_mut().unwrap().remove("overrides");
 data["ops"].as_object_mut().unwrap().remove("previous");
 for share in data["ops"]["shares"].as_object_mut().unwrap().values_mut(){

  share.as_object_mut().unwrap().remove("token");
 }
 data["certificates"]=json!(a.data.certificates.iter().map(|(k,(s,_,_))|(k.clone(),s)).collect::<Map<_>>());
 for (k,source) in &a.data.sources{
  let s=&mut data["sources"][k];
  s["remote"]=json!(source["url"].as_str().is_some_and(|x|!x.is_empty()));
  for field in ["url","previous","pending"]{s.as_object_mut().unwrap().remove(field);}
 }
 for (k,m) in &a.data.machines{
  for field in ["receipts","pending","pending_hash","ledger_id","unavailable"]{data["machines"][k].as_object_mut().unwrap().remove(field);}
  data["machines"][k]["synced"]=json!(a.data.plan(k).is_ok_and(|p|hash(&serde_json::to_string(&p).unwrap())==m.applied));
 }
 for k in a.data.members.keys(){
  data["members"][k]["used"]=json!(a.data.usage(k));

 }
 for (k,g) in &a.data.grants{data["grants"][k]["confirmed"]=json!(a.data.confirmed(k,g));data["grants"][k]["active"]=json!(a.data.active(g));}
 for k in ["machines","listeners","exits","grants","members","sources"]{
  for o in data[k].as_object_mut().unwrap().values_mut(){
   for field in ["authHash","raw","ticket","private_key","password","key","token","lines"]{o.as_object_mut().unwrap().remove(field);}
  }
 }
 data["origin"]=json!(a.origin);Json(data).into_response()
}
async fn action(State(app):State<Shared>,h:HeaderMap,Json(v):Json<Value>)->Response{
 let mut a=app.lock().unwrap();if !a.allowed(&h){return denied()}
 match a.change(|d|{
  let op=v["op"].as_str().unwrap_or("").to_string();
  let key=v["id"].as_str().unwrap_or("").to_string();
  ensure!(op.len()<=40,"操作名过长");
  let result=d.action(v)?;d.log_event(&op,&key);Ok(result)
 }){Ok(x)=>Json(x).into_response(),Err(e)=>(StatusCode::BAD_REQUEST,e.to_string()).into_response()}
}
async fn enroll(State(app):State<Shared>,Path(s):Path<String>,Json(v):Json<Value>)->Response{
 let Some(ticket)=v["ticket"].as_str().filter(|t|t.len()==64&&t.bytes().all(|b|b.is_ascii_hexdigit())) else{return denied()};
 let digest=hash(ticket);
 let mut a=app.lock().unwrap();
 if !a.data.machines.get(&s).is_some_and(|m|m.auth.is_empty()&&m.until>now()&&bool::from(m.ticket.as_bytes().ct_eq(digest.as_bytes()))){return denied()}
 let result=a.change(|d|{
  let m=d.machines.get_mut(&s).context("unknown")?;
  ensure!(m.auth.is_empty()&&m.until>now()&&m.ticket==hash(v["ticket"].as_str().unwrap_or("")),"denied");
  m.ticket.clear();m.receipts.clear();m.pending.clear();m.pending_hash.clear();m.blocked=false;m.applied.clear();m.seen=0;let token=secret();m.auth=hash(&token);Ok(token)
 });
 match result{Ok(token)=>Json(json!({"token":token})).into_response(),Err(_)=>denied()}
}
async fn ws(State(app):State<Shared>,Path(s):Path<String>,h:HeaderMap,w:WebSocketUpgrade)->Response{
 let digest=hash(h.get("authorization").and_then(|v|v.to_str().ok()).unwrap_or(""));
 if !app.lock().unwrap().data.machines.get(&s).is_some_and(|m|m.auth==digest&&!m.blocked){return denied()}
 w.max_message_size(1024*1024).on_upgrade(move|mut socket|async move{
  let mut last=None::<std::time::Instant>;
  while let Ok(Some(Ok(Message::Text(t))))=tokio::time::timeout(Duration::from_secs(100),socket.recv()).await{
   if last.is_some_and(|at|at.elapsed()<Duration::from_millis(500)){break}
   last=Some(std::time::Instant::now());
   let Ok(report)=serde_json::from_str::<Report>(&t) else{break};
   if report.ledger_id.is_empty(){break}
   let reply={
    let mut a=app.lock().unwrap();
    if !a.data.machines.get(&s).is_some_and(|m|m.auth==digest){break}
    a.change(|d|d.reply(&s,report))
   };
   let Ok(reply)=reply else{break};
   if socket.send(Message::Text(reply.into())).await.is_err(){break}
  }
 })
}
fn uri(i:&Inbound,key:&str)->String{
 if i.kind=="forward"{return String::new()}
 if i.kind=="vmess"{
  return format!("vmess://{}",STANDARD.encode(json!({"v":"2","ps":i.name,"add":i.host,"port":if i.public_port==0{i.port}else{i.public_port},"id":key,"aid":0,"scy":"aes-128-gcm","net":if i.transport.is_empty(){"tcp"}else{&i.transport},"type":"none","path":i.path,"tls":"tls","sni":i.sni}).to_string()))
 }
 let scheme=if i.kind=="shadowsocks"{"ss"}else{&i.kind};
 let host=if i.host.contains(':'){format!("[{}]",i.host)}else{i.host.clone()};
 let port=if i.public_port==0{i.port}else{i.public_port};
 let auth=match scheme{"ss"=>base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(format!("aes-256-gcm:{key}")),_=>key.into()};
 let mut url=url::Url::parse(&format!("{scheme}://{auth}@{host}:{port}")).unwrap();
 if scheme!="ss" {
  let mut q=url.query_pairs_mut();q.append_pair("sni",&i.sni);
  if matches!(scheme,"vless"|"trojan"){
   q.append_pair("security",&i.tls).append_pair("type",if i.transport.is_empty(){"tcp"}else{&i.transport});
   if scheme=="vless"{q.append_pair("encryption","none");}
   if i.tls=="reality"{q.append_pair("pbk",&i.public_key).append_pair("sid",&i.sid).append_pair("fp","chrome");}
   if !i.transport.is_empty(){
    if i.transport=="grpc"{
     let sn=i.path.trim_start_matches('/').to_string();
     q.append_pair("serviceName",&sn);
    }else{q.append_pair("path",&i.path);}
   }
   if i.transport=="xhttp"{q.append_pair("mode","stream-one");}
   if matches!(i.transport.as_str(),"http"|"httpupgrade"){q.append_pair("host",&i.sni);}
  }
 }
 url.set_fragment(Some(&percent_encoding::utf8_percent_encode(&i.name,percent_encoding::NON_ALPHANUMERIC).to_string()));url.to_string()
}
async fn share(State(app):State<Shared>,Path(token):Path<String>,Query(q):Query<Map<String>>)->Response{
 static RENDERS:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(3);
 if token.len()!=64||!token.bytes().all(|b|b.is_ascii_hexdigit()){return StatusCode::NOT_FOUND.into_response()}
 let Ok(permit)=RENDERS.try_acquire() else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 let (snapshot,member,profile,target)={
 let a=app.lock().unwrap();let d=&a.data;
 let share=d.ops.shares.values().find(|s|s.token==token);
 let entry=if let Some(s)=share{d.members.get_key_value(&s.member)}else{d.members.iter().find(|(_,m)|m.token==token)};
 let Some((k,m))=entry else{return StatusCode::NOT_FOUND.into_response()};
 if !m.limit.active(d.usage(k)){return StatusCode::FORBIDDEN.into_response()}
 let default=profile::Profile::default();
 let p=share.and_then(|s|d.ops.profiles.get(&s.profile)).unwrap_or(&default);
 let target=q.get("target").map(String::as_str).unwrap_or("base64");
 if !matches!(target,"uri"|"base64"|"mihomo"|"sing-box"|"biao-box"){return StatusCode::BAD_REQUEST.into_response()}
 (d.clone(),k.clone(),p.clone(),target.to_owned())
 };
 tokio::task::spawn_blocking(move||{
  let _permit=permit;
  profile::render(&snapshot,&member,&snapshot.members[&member],&target,&profile)
   .unwrap_or_else(|_|(StatusCode::UNPROCESSABLE_ENTITY,"配置无法转换，请检查协议及规则").into_response())
 }).await.unwrap_or_else(|_|StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
async fn reveal(State(app):State<Shared>,h:HeaderMap,Path((kind,k)):Path<(String,String)>)->Response{
 let a=app.lock().unwrap();
 if !a.allowed(&h){return denied()}
 let d=&a.data;
 let result=match kind.as_str(){
  "member"=>d.members.get(&k).map(|m|format!("{}/s/{}",a.origin,m.token)),
  "share"=>d.ops.shares.get(&k).map(|s|format!("{}/s/{}",a.origin,s.token)),
  "grant"=>d.grants.get(&k).filter(|g|d.active(g)).and_then(|g|{
    let l=d.listeners.get(&g.listener)?;
    let machine=d.machines.get(&l.server)?;
    if machine.blocked || !d.confirmed(&k,g){return None}
    Some(uri(&l.i,&g.key))
  }),
  _=>None
 };
 match result{Some(v)=>Json(json!({"value":v})).into_response(),None=>(StatusCode::CONFLICT,"尚未应用、已停用或对象已移除").into_response()}
}
async fn convert(State(app):State<Shared>,h:HeaderMap,Json(v):Json<Value>)->Response{
 let p={
  let a=app.lock().unwrap();if !a.allowed(&h){return denied()}
  a.data.ops.profiles.get(v["profile"].as_str().unwrap_or("")).cloned().unwrap_or_default()
 };
 let text=v["text"].as_str().unwrap_or("");
 let Ok(lines)=codec::parse(text) else{return (StatusCode::BAD_REQUEST,"无法识别输入或存在未支持的参数").into_response()};
 let mut temp=Data::default();
 temp.sources.insert("local".into(),json!({"name":"输入","lines":lines}));
 let member=Member{external:vec!["local".into()],..Default::default()};
 profile::render(&temp,"",&member,v["target"].as_str().unwrap_or("uri"),&p)
  .unwrap_or_else(|_|(StatusCode::UNPROCESSABLE_ENTITY,"无法按所选方案和目标转换").into_response())
}
async fn preview(State(app):State<Shared>,h:HeaderMap,Path(k):Path<String>)->Response{
 let a=app.lock().unwrap();if !a.allowed(&h){return denied()}
 let d=&a.data;let Some(s)=d.ops.shares.get(&k) else{return StatusCode::NOT_FOUND.into_response()};
 let p=d.ops.profiles.get(&s.profile).cloned().unwrap_or_default();
 profile::render(d,&s.member,&d.members[&s.member],"preview",&p).unwrap_or_else(|e|(StatusCode::BAD_REQUEST,e.to_string()).into_response())
}
fn mihomo(i:&Inbound,key:&str,uid:&str)->Value{
 let mut v=json!({"name":format!("{}-{}",i.name,&uid[..8]),"type":if i.kind=="shadowsocks"{"ss"}else{i.kind.as_str()},"server":i.host,"port":if i.public_port==0{i.port}else{i.public_port},"udp":true});
 if i.kind=="vmess"{v["uuid"]=json!(key);v["cipher"]=json!("aes-128-gcm");v["alterId"]=json!(0)}
 if matches!(i.kind.as_str(),"vless"|"tuic"){v["uuid"]=json!(parts(key).0)}
 if !matches!(i.kind.as_str(),"vless"|"vmess"){v["password"]=json!(parts(key).1)}
 if i.kind=="shadowsocks"{v["cipher"]=json!("aes-256-gcm");return v}
 if matches!(i.kind.as_str(),"vless"|"vmess"){v["tls"]=json!(true);v["servername"]=json!(i.sni)}else{v["sni"]=json!(i.sni)}
 if i.tls=="reality"{v["client-fingerprint"]=json!("chrome");v["reality-opts"]=json!({"public-key":i.public_key,"short-id":i.sid});}
 if !i.transport.is_empty(){
  v["network"]=json!(i.transport);
  if i.transport=="ws"{v["ws-opts"]=json!({"path":i.path})}
  else if i.transport=="grpc"{v["grpc-opts"]=json!({"grpc-service-name":i.path.trim_start_matches('/')})}
  else if i.transport=="httpupgrade"{v["http-opts"]=json!({"path":i.path})}
  else if i.transport=="xhttp"{v["xhttp-opts"]=json!({"path":i.path,"mode":"stream-one"})}
  else if i.transport=="http"{v["http-opts"]=json!({"path":i.path,"headers":{"Host":i.sni.clone()}})}
  else{v["ws-opts"]=json!({"path":i.path})}
 }
 v
}
#[tokio::main]
async fn main()->anyhow::Result<()>{
 let _=rustls::crypto::ring::default_provider().install_default();
 let origin=env::var("PUBLIC_URL")?.trim_end_matches('/').to_string();
 let url=url::Url::parse(&origin)?;
 ensure!(url.scheme()=="https"&&url.origin().ascii_serialization()==origin,"PUBLIC_URL 必须是 HTTPS 源站地址");
 let key=env::var("DATA_KEY")?;let token=env::var("ADMIN_TOKEN")?;
 ensure!(key.len()>=32 && token.len()>=32 && key!=token,"需要两个独立的长密钥");
 let cipher=Aes256Gcm::new_from_slice(&sha2key(&key)).unwrap();
 let db=Connection::open("/data/nodesub.db")?;
 db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS state(id INTEGER PRIMARY KEY,n BLOB,b BLOB);")?;
 use rusqlite::OptionalExtension;
 let row:Option<(Vec<u8>,Vec<u8>)>=db.query_row("SELECT n,b FROM state WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
 let data:Data=if let Some((n,b))=row{
  ensure!(n.len()==12,"数据库损坏");serde_json::from_slice(&cipher.decrypt(aes_gcm::Nonce::from_slice(&n),b.as_slice()).map_err(|_|anyhow::anyhow!("密钥错误或数据损坏"))?)?
 }else{Data::default()};

 let shared=Arc::new(Mutex::new(App{db,cipher,data,admin:hash(&token),origin}));
 shared.lock().unwrap().change(|_|Ok(()))?;
 tokio::spawn(notify::run(shared.clone()));
 tokio::spawn(sources::worker(shared.clone()));
 let app=Router::new().route("/",get(||async{Html(include_str!("../web/index.html"))}))
 .route("/app.js",get(||async{([("content-type","application/javascript")],include_str!("../web/app.js"))}))
 .route("/rebind",get(||async{include_str!("../deploy/rebind.sh")}))
 .route("/agent-retire",get(||async{include_str!("../deploy/retire.sh")}))
 .route("/agent-certs",get(||async{include_str!("../deploy/certificates.sh")}))
 .route("/install",get(||async{include_str!("../deploy/install.sh")}))
 .route("/artifact/{name}",get(artifact))
 .route("/api/maintenance",get(maintenance::status).post(maintenance::submit).layer(axum::extract::DefaultBodyLimit::max(2048)))
 .route("/api/state",get(state)).route("/api/action",post(action)).route("/api/matrix/{core}",get(matrix))
 .route("/enroll/{id}",post(enroll).layer(axum::extract::DefaultBodyLimit::max(1024))).route("/ws/{id}",get(ws)).route("/s/{token}",get(share))
 .route("/api/reveal/{kind}/{id}",post(reveal))
 .route("/api/cache/{tag}/{arch}",post(cache::prepare))
 .route("/release/{id}/{tag}/{arch}",get(cache::fetch))
 .route("/api/catalog",get(catalog::list))
 .route("/api/convert",post(convert))
 .route("/api/backup",get(manage::backup))
 .route("/api/restore",post(manage::restore).layer(axum::extract::DefaultBodyLimit::max(64*1024*1024)))
 .route("/api/preview/{id}",get(preview))
 .route("/health",get(||async{"ok"}))
 .layer(axum::middleware::from_fn_with_state(shared.clone(),protect_admin))
 .layer(axum::middleware::map_response(|mut r:Response|async move{
  r.headers_mut().insert("x-content-type-options","nosniff".parse().unwrap());
  r.headers_mut().insert("x-frame-options","DENY".parse().unwrap());
  r.headers_mut().insert("cache-control","no-store".parse().unwrap());
  r.headers_mut().insert("referrer-policy","no-referrer".parse().unwrap());
  r.headers_mut().insert("content-security-policy","default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'self'".parse().unwrap());r
 })).with_state(shared);
 match env::var("NODESUB_TLS").as_deref(){
  Ok("1")=>{
   let tls=axum_server::tls_rustls::RustlsConfig::from_pem_file("/tls/fullchain.pem","/tls/privkey.pem").await?;
   axum_server::bind_rustls("0.0.0.0:8080".parse()?,tls).serve(app.into_make_service()).await?;
  }
  Ok("0")|Err(std::env::VarError::NotPresent)=>{
   axum::serve(tokio::net::TcpListener::bind("0.0.0.0:8080").await?,app).await?;
  }
  _=>anyhow::bail!("NODESUB_TLS 参数无效")
 }
 Ok(())
}
fn sha2key(key:&str)->[u8;32]{use sha2::Digest;sha2::Sha256::digest(key.as_bytes()).into()}
async fn artifact(Path(name):Path<String>)->Response{
 if !matches!(name.as_str(),"agent-key.pem"|"agent-amd64"|"agent-arm64"|"core-amd64"|"core-arm64"|"SHA256SUMS"){return StatusCode::NOT_FOUND.into_response()}
 match tokio::fs::read(format!("/artifacts/{name}")).await{Ok(b)=>b.into_response(),Err(_)=>StatusCode::NOT_FOUND.into_response()}
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn port_mapping(){
  let pool=[12001,12002];
  assert_eq!(mappings(&pool,"12001-12002=22001-22002").unwrap()[&12002],22002);
  for bad in ["12001=22001,12002=22001","12001-12002=22001","12003=22001"]{
   assert!(mappings(&pool,bad).is_err());
  }
 }
 #[test]fn ranges(){assert_eq!(ports("3001,3000-3002").unwrap(),[3000,3001,3002]);assert!(ports("4000-3000").is_err())}
 #[test]fn provisioning()->anyhow::Result<()>{
  let mut d=Data::default();
  let host=d.action(json!({"op":"machine","data":{"name":"A","host":"example.org","pool":"23456","stats":0}}))?["id"].as_str().unwrap().to_owned();
  let member=d.action(json!({"op":"member","data":{"name":"Alice"}}))?["id"].as_str().unwrap().to_owned();
  let request=json!({"op":"listener","member":member,"data":{"server":host,"name":"Test","kind":"vless","listen":"::","tls":"tls","cert":"example","sni":"example.org"}});
  d.action(request.clone())?;
  assert!(d.action(request).is_err());
  let p=d.plan(&host)?;
  assert_eq!(p.entries[0].0.port,23456);
  assert_eq!(p.entries[0].1.len(),1);
  assert!(config(&p)?["experimental"].is_null());
  let persisted:Data=serde_json::from_slice(&serde_json::to_vec(&d)?)?;
  assert_eq!(serde_json::to_string(&persisted.plan(&host)?)?,serde_json::to_string(&p)?);
  let uid=p.entries[0].1[0].name.clone();
  d.reply(&host,Report::default())?;
  assert!(!d.confirmed(&uid,&d.grants[&uid]));
  let applied=hash(&serde_json::to_string(&p)?);
  d.reply(&host,Report{applied,..Default::default()})?;
  assert!(d.confirmed(&uid,&d.grants[&uid]));
  d.action(json!({"op":"renew","id":uid}))?;
  assert!(!d.confirmed(&uid,&d.grants[&uid]));
  d.members.get_mut(&member).unwrap().limit.disabled=true;
  assert_eq!(config(&d.plan(&host)?)?["inbounds"],json!([]));Ok(())
 }
 #[test]fn replay(){
  let mut d=Data::default();d.machines.insert("a".into(),Machine::default());d.listeners.insert("l".into(),Listener{server:"a".into(),..Default::default()});
  d.grants.insert("g".into(),Grant{listener:"l".into(),..Default::default()});
  for n in [10,10,5,17]{let mut r=Report::default();r.totals.insert("g/up".into(),n);d.report("a",r).unwrap();}
  assert_eq!(d.grants["g"].up,17);
 }
}
