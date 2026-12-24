use super::*;
use anyhow::Result;
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
pub struct Ops{
 pub profiles:Map<profile::Profile>,pub days:Map<Usage>,pub log:Vec<Value>,
 pub shares:Map<Share>,pub previous:Map<Listener>,pub alerts:Vec<Value>
}
#[derive(Clone,Serialize,Deserialize)]
pub struct Share{pub name:String,pub member:String,pub profile:String,pub token:String}
impl Data{
 pub fn log_event(&mut self,event:&str,key:&str){
  self.ops.log.insert(0,json!({"at":now(),"action":event,"object":key}));
  self.ops.log.truncate(300);
 }
 pub fn record(&mut self){
  let today=chrono::Utc::now().format("%Y-%m-%d").to_string();
  let totals=self.members.keys().map(|k|(k.clone(),self.total(k))).collect();
  self.ops.days.insert(today,totals);
  while self.ops.days.len()>93{self.ops.days.pop_first();}
 }
 pub fn manage(&mut self,op:&str,k:&str,v:Value)->Result<Value>{
  let value=|name:&str|v[name].as_str().unwrap_or("");
  let key=if k.is_empty(){id()}else{k.to_owned()};
  match op{
   "profile"=>{
    let p:profile::Profile=serde_json::from_value(v.clone())?;p.validate()?;
    self.ops.profiles.insert(key.clone(),p);
   }
   "share"=>{
    let member=value("member");let profile=value("profile");
    ensure!(self.members.contains_key(member)&&(profile.is_empty()||self.ops.profiles.contains_key(profile)),"成员或方案不存在");
    self.ops.shares.insert(key.clone(),Share{name:value("name").into(),member:member.into(),profile:profile.into(),token:secret()});
   }
   "dropShare"=>{self.ops.shares.remove(k);}
   "dropProfile"=>{
    ensure!(!self.ops.shares.values().any(|s|s.profile==k),"方案仍有关联");
    self.ops.profiles.remove(k);
   }
   "batch"=>{
    let m=value("member");
    for l in v["listeners"].as_array().context("未选择入站")?{
     let l=l.as_str().context("无效入站")?;
     if !self.grants.values().any(|g|g.listener==l&&g.member==m){self.grant(l,m)?}
    }
   }
   "rename"=>{
    let name=value("name").trim();ensure!(!name.is_empty(),"名称为空");
    if let Some(m)=self.members.get_mut(k){m.name=name.into()}
    else if let Some(a)=self.machines.get_mut(k){a.name=name.into()}
    else if let Some(n)=self.listeners.get_mut(k){n.i.name=name.into()}
    else if let Some(s)=self.sources.get_mut(k){s["name"]=json!(name)}
    else{anyhow::bail!("记录不存在")}
   }
   "deleteMember"=>{
    ensure!(!self.grants.values().any(|g|g.member==k),"请先移除关联凭据");
    self.ops.shares.retain(|_,s|s.member!=k);self.members.remove(k);self.archived.remove(k);self.member_base.remove(k);
   }
   "deleteGrant"=>{
    let g=self.grants.get(k).context("凭据不存在")?;ensure!(g.limit.disabled,"请先停用");
    let l=&self.listeners[&g.listener];let a=&self.machines[&l.server];
    ensure!(a.seen>now()-60&&a.applied==hash(&serde_json::to_string(&self.plan(&l.server)?)?),"等待远端确认停用");
    *self.archived.entry(g.member.clone()).or_default()+=g.up+g.down;
    self.grants.remove(k);
    for dir in ["up","down"]{self.counters.remove(&format!("{k}/{dir}"));}
   }
   "deleteServer"=>{
    ensure!(self.machines.get(k).context("服务器不存在")?.blocked&&!self.listeners.values().any(|l|l.server==k),"先删除入站并撤销绑定");
    self.machines.remove(k);self.certificates.retain(|_,(owner,_,_)|owner!=k);
   }
   "updateListener"|"undoListener"=>{
    let old=self.listeners.get(k).context("入站不存在")?.clone();
    let mut new=if op=="undoListener"{self.ops.previous.get(k).context("没有历史版本")?.clone()}else{
     let mut fields=json!(old);
     for name in ["host","name","listen","sni","cert","tls","transport","path","public_key","private_key","sid","exit","forward_host","forward_port","network"]{
      if let Some(x)=v.get(name){if name!="private_key"||x!=""{fields[name]=x.clone()}}
     }
     serde_json::from_value(fields)?
    };
    new.i.port=old.i.port;new.i.public_port=old.i.public_port;
    let core={
     let server=&self.machines.get(&old.server).context("服务器不存在")?.core;
     if server.is_empty(){cores::CORE_BIAO.to_string()}else{server.clone()}
    };
    new.i.validate_for(&core)?;
    let server=old.server.clone();
    self.ops.previous.insert(k.into(),old);self.listeners.insert(k.into(),new);self.plan(&server)?;
   }
   "exitNode"=>{
    let n=codec::convert(value("uri"))?;
    let e=Exit{name:value("name").into(),kind:"node".into(),raw:n.sing,..Default::default()};
    e.validate()?;self.exits.insert(key.clone(),e);
   }
   op @ ("pool"|"chain")=>{
    let choices:Vec<String>=serde_json::from_value(v["choices"].clone())?;
    let min=if op=="pool"{2}else{1};
    ensure!((min..=128).contains(&choices.len())&&choices.iter().collect::<std::collections::HashSet<_>>().len()==choices.len()&&choices.iter().all(|x|self.exits.get(x).is_some_and(|e|!matches!(e.kind.as_str(),"pool"|"chain"))),"出口成员无效");
    self.exits.insert(key.clone(),Exit{name:value("name").into(),kind:op.into(),choices,..Default::default()});
   }
   "selfCert"=>{
    let host=value("host");ensure!(valid_host(host),"域名无效");
    let cert=rcgen::generate_simple_self_signed(vec![host.to_owned()])?;
    let pem=cert.cert.pem();
    let mut r=self.action(json!({"op":"cert","data":{"server":value("server"),"pem":pem,"private":cert.key_pair.serialize_pem()}}))?;
    r["pem"]=json!(pem);return Ok(r)
   }
   "upgrade"=>{
    let tag=value("tag");ensure!(tag.is_empty()||valid_tag(tag),"需要 v主版.次版.补丁版");
    let core=value("core");
    if !core.is_empty(){ensure!(cores::valid_core(core),"核心类型无效");}
    for server in v["servers"].as_array().context("未选择机器")?{
     let a=self.machines.get_mut(server.as_str().context("服务器编号")?).context("服务器不存在")?;
     let previous=a.release.clone();
     a.release=if v["rollback"]==true{a.previous_release.clone().context("没有上一个版本")?}else{tag.into()};
     a.previous_release=Some(previous);a.revision+=1;
     if !core.is_empty(){a.core=core.into();}
    }
   }
   "schedule"=>{
    let seconds=v["seconds"].as_u64().context("间隔无效")?;
    ensure!((900..=604800).contains(&seconds),"间隔应在 15 分钟至 7 天之间");
    let source=self.sources.get_mut(k).context("来源不存在")?;
    source["interval"]=json!(seconds);source["next"]=json!(now()+seconds as i64);
   }
   _=>anyhow::bail!("未知操作")
  }
  Ok(json!({"id":key}))
 }
}
pub async fn backup(State(app):State<Shared>,h:HeaderMap)->Response{
 let a=app.lock().unwrap();if !a.allowed(&h){return denied()}
 let nonce=Aes256Gcm::generate_nonce(&mut OsRng);
 let mut body=b"NSB1".to_vec();body.extend_from_slice(&nonce);
 let Ok(ciphertext)=a.cipher.encrypt(&nonce,serde_json::to_vec(&a.data).unwrap().as_slice())else{return StatusCode::INTERNAL_SERVER_ERROR.into_response()};
 body.extend(ciphertext);
 ([("content-type","application/octet-stream"),("content-disposition","attachment; filename=nodesub.nsb")],body).into_response()
}
pub async fn restore(State(app):State<Shared>,h:HeaderMap,body:axum::body::Bytes)->Response{
 let mut a=app.lock().unwrap();if !a.allowed(&h){return denied()}
 if body.len()<32||!body.starts_with(b"NSB1"){return StatusCode::BAD_REQUEST.into_response()}
 let Ok(plain)=a.cipher.decrypt(aes_gcm::Nonce::from_slice(&body[4..16]),&body[16..])else{return StatusCode::BAD_REQUEST.into_response()};
 let Ok(mut d)=serde_json::from_slice::<Data>(&plain) else{return StatusCode::BAD_REQUEST.into_response()};
 if d.listeners.values().any(|l|!d.machines.contains_key(&l.server)||l.i.validate().is_err())
  || d.grants.iter().any(|(id,g)|uuid::Uuid::parse_str(id).is_err()||!d.members.contains_key(&g.member)||!d.listeners.contains_key(&g.listener)||g.up.checked_add(g.down).is_none())
  || d.ops.shares.values().any(|s|!d.members.contains_key(&s.member)||(!s.profile.is_empty()&&!d.ops.profiles.contains_key(&s.profile)))
  || d.ops.profiles.values().any(|p|p.validate().is_err())
  || d.sources.values().any(|s|!s.is_object()||!s["lines"].is_array())
  || d.machines.keys().any(|k|d.delivery(k).is_err()){return StatusCode::BAD_REQUEST.into_response()}
 if h.get("x-confirm-restore").and_then(|x|x.to_str().ok())!=Some(sha2sum(&body).as_str()){
  return Json(json!({"confirm":sha2sum(&body),"servers":d.machines.len(),"members":d.members.len()})).into_response()
 }
 for m in d.machines.values_mut(){m.ticket.clear();m.seen=0;m.applied.clear();m.blocked=true;m.auth.clear();m.pending.clear();m.receipts.clear();m.pending_hash.clear();m.metering=false;m.agent_status.clear()}
 for s in d.sources.values_mut(){s["generation"]=json!(id());}
 d.log_event("restore","");d.roll();
 match a.change(|old|{*old=d;Ok(())}){Ok(())=>Json(json!({"restored":true})).into_response(),Err(_)=>StatusCode::INTERNAL_SERVER_ERROR.into_response()}
}
fn sha2sum(bytes:&[u8])->String{use sha2::Digest;format!("{:x}",sha2::Sha256::digest(bytes))}
