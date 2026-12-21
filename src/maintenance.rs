use super::*;
use tokio::io::{AsyncReadExt,AsyncWriteExt};
use tokio::net::UnixStream;
static REQUESTS:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(4);

async fn exchange(request:Value)->anyhow::Result<Value>{
 let mut socket=UnixStream::connect("/control/manager.sock").await?;
 let mut bytes=serde_json::to_vec(&request)?;
 ensure!(bytes.len()<1000,"维护请求过大");
 bytes.push(b'\n');
 socket.write_all(&bytes).await?;
 let mut result=Vec::new();
 socket.take(65536).read_to_end(&mut result).await?;
 Ok(serde_json::from_slice(&result)?)
}
async fn send(request:Value)->Response{
 let Ok(_permit)=REQUESTS.try_acquire()else{return StatusCode::TOO_MANY_REQUESTS.into_response()};
 match tokio::time::timeout(Duration::from_secs(15),exchange(request)).await{
  Ok(Ok(v)) if v.get("error").is_some()=>(StatusCode::CONFLICT,Json(v)).into_response(),
  Ok(Ok(v))=>Json(v).into_response(),
  _=>(StatusCode::SERVICE_UNAVAILABLE,Json(json!({"error":"维护服务未连接。请在主控服务器使用安装菜单 5 修复。"}))).into_response()
 }
}
pub async fn status(State(app):State<Shared>,h:HeaderMap)->Response{
 if !app.lock().unwrap().allowed(&h){return denied()}
 send(json!({"op":"status"})).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request{op:String,nonce:String,target:String}
impl Request{
 fn valid(&self)->bool{
  if self.nonce.len()!=48||!self.nonce.bytes().all(|b|b.is_ascii_hexdigit()){return false}
  match self.op.as_str(){
   "upgrade"=>valid_tag(&self.target),
   "local"=>self.target.strip_prefix("sha256:").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())),
   "core"=>self.target.split_once('/').is_some_and(|(v,a)|valid_tag(v)&&matches!(a,"amd64"|"arm64")),
   "check"|"sync"|"restart"|"renew"=>self.target.is_empty(),
   _=>false
  }
 }
}
pub async fn submit(State(app):State<Shared>,h:HeaderMap,Json(r):Json<Request>)->Response{
 if !r.valid(){return StatusCode::BAD_REQUEST.into_response()}
 {
  let mut a=app.lock().unwrap();
  if !a.allowed(&h)||h.get("x-nodesub-operation").and_then(|v|v.to_str().ok())!=Some(r.op.as_str()){return denied()}
  if a.change(|d|{d.log_event(&format!("maintenance/{}",r.op),&r.target);Ok(())}).is_err(){
   return StatusCode::INTERNAL_SERVER_ERROR.into_response()
  }
 }
 send(json!({"op":r.op,"nonce":r.nonce,"target":r.target})).await
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn maintenance_inputs(){
  let valid=|op:&str,target:&str|Request{op:op.into(),nonce:"1".repeat(48),target:target.into()}.valid();
  assert!(valid("upgrade","v1.2.3"));
  assert!(valid("core","v1.2.3/arm64"));
  assert!(!valid("upgrade","latest"));
  assert!(!valid("restart","extra"));
  assert!(!valid("unknown",""));
 }
}
