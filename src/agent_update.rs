//! Install only signed releases for this machine. The incumbent remains the service
//! executable until the candidate has completed two authenticated exchanges.
use super::*;
use sha2::{Digest,Sha256};
use std::os::unix::{fs::PermissionsExt,process::CommandExt};

const LIVE:&str="bin/nodesub-agent";
const NEXT:&str="bin/.agent-next";
const OLD:&str="bin/.agent-before";
const FAILED:&str=".agent-attempt";
const SERIAL:&str=".agent-serial";

fn checksum(b:&[u8])->String{format!("{:x}",Sha256::digest(b))}
fn cleanup(){
 for name in [NEXT,"bin/.agent-next.next",OLD,".agent-signature",".agent-message",".agent-receipt"]{
  if let Err(e)=fs::remove_file(name){
   if e.kind()!=std::io::ErrorKind::NotFound{eprintln!("清理 {name} 失败: {e}")}
  }
 }
}
pub fn start(trial:bool)->Result<String>{
 let digest=checksum(&fs::read("/proc/self/exe")?);
 if !trial{
  ensure!(checksum(&fs::read(LIVE)?)==digest,"Agent 正在被替换");
  cleanup();
 }
 Ok(digest)
}
pub fn last_error()->String{
 if !Path::new("agent-key.pem").is_file(){return "未绑定升级公钥".into()}
 if Path::new(FAILED).is_file(){return "升级未确认，保留旧版，稍后重试".into()}
 "运行中".into()
}
fn verify(u:&AgentUpdate)->Result<()>{
 let arch=agent_arch(std::env::consts::ARCH).context("架构不支持")?;
 ensure!(u.valid(arch),"升级清单无效");
 save(".agent-message",u.signed_text().as_bytes())?;
 save(".agent-signature",&u.signature)?;
 let ok=Command::new("openssl").args(["dgst","-sha256","-verify","agent-key.pem","-signature",".agent-signature",".agent-message"]).output()?;
 ensure!(ok.status.success(),"Agent 签名校验失败");
 if Path::new(SERIAL).exists(){
  let serial=fs::read_to_string(SERIAL)?.trim().parse::<u64>()?;
  ensure!(u.serial>serial,"拒绝重放旧发布");
 }
 Ok(())
}
pub fn record_current(u:&AgentUpdate)->Result<()>{
 if fs::read_to_string(SERIAL).is_ok_and(|s|s.trim()==u.serial.to_string()){return Ok(())}
 let valid=verify(u);
 cleanup();
 valid?;
 save(SERIAL,u.serial.to_string().as_bytes())
}
async fn fetch(u:&AgentUpdate,addr:&str)->Result<()>{
 verify(u)?;
 let (host,_)=addr.strip_prefix("wss://").context("需要 WSS")?.split_once("/ws/").context("地址错误")?;
 let mut res=reqwest::Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none())
  .timeout(Duration::from_secs(35)).build()?.get(format!("https://{host}/artifact/agent-{}",u.arch)).send().await?.error_for_status()?;
 let mut bytes=Vec::new();
 while let Some(chunk)=res.chunk().await?{
  ensure!(bytes.len()+chunk.len()<=100_000_000,"升级包过大");bytes.extend_from_slice(&chunk)
 }
 ensure!(checksum(&bytes)==u.sha256,"Agent 文件摘要不符");
 let cpu=if u.arch=="amd64"{62}else{183};
 ensure!(bytes.len()>64&&bytes.starts_with(b"\x7fELF\x02\x01")&&bytes[18..20]==[cpu,0],"Agent 架构不符");
 save(NEXT,&bytes)?;
 fs::set_permissions(NEXT,fs::Permissions::from_mode(0o700))?;
 Ok(())
}
pub async fn consider(u:&AgentUpdate,addr:&str)->Result<()>{
 if let Ok(last)=fs::read_to_string(FAILED){
  if let Some((hash,at))=last.split_once(' '){
   if hash==u.sha256&&now().saturating_sub(at.parse().unwrap_or(0))<600{return Ok(())}
  }
 }
 save(FAILED,format!("{} {}",u.sha256,now()).as_bytes())?;
 if let Err(e)=fetch(u,addr).await{cleanup();return Err(e)}
 // The child can update its ledger, so always restart from disk afterwards.
 let mut child=match tokio::process::Command::new(NEXT).arg("--trial").kill_on_drop(true).spawn(){
  Ok(child)=>child,
  Err(e)=>{cleanup();return Err(e.into())}
 };
 let outcome=timeout(Duration::from_secs(100),child.wait()).await;
 if !matches!(&outcome,Ok(Ok(_))){let _=child.kill().await;let _=child.wait().await;}
 let accepted=matches!(outcome,Ok(Ok(s)) if s.success())&&
  fs::read_to_string(".agent-receipt").is_ok_and(|s|s==u.sha256);
 if accepted{
  if checksum(&fs::read(NEXT)?)!=u.sha256{
   cleanup();
   return Err(Command::new(LIVE).exec().into())
  }
  if let Err(err)=fs::hard_link(LIVE,OLD){
   eprintln!("无法创建临时回退文件: {err}");
   cleanup();return Err(Command::new(LIVE).exec().into())
  }
  let before=fs::read(SERIAL).unwrap_or_default();
  fs::rename(NEXT,LIVE)?;
  fs::File::open("bin")?.sync_all()?;
  save(SERIAL,u.serial.to_string().as_bytes())?;
  fs::remove_file(FAILED)?;
  let err=Command::new(LIVE).exec();
  fs::rename(OLD,LIVE)?;
  if before.is_empty(){fs::remove_file(SERIAL)?}else{save(SERIAL,&before)?}
  save(FAILED,format!("{} {}",u.sha256,now()).as_bytes())?;
  eprintln!("启动失败，恢复旧版: {err}");
 }
 cleanup();
 Err(Command::new(LIVE).exec().into())
}
