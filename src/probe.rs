use super::*;
use std::{collections::BTreeMap,os::unix::fs::PermissionsExt};
use serde_json::json;
#[derive(Default,Clone)]
pub struct Sample{pub at:i64,pub latency:BTreeMap<String,i64>}

async fn one(i:&Inbound,a:&Account)->Result<i64>{
 let address=match i.listen.as_str(){"0.0.0.0"=>"127.0.0.1","::"=>"::1",s=>s};
 ensure!(address.parse::<std::net::IpAddr>()?.is_loopback(),"仅允许本机回环探测");
 let mut outbound=i.outbound(a);
 outbound["server"]=json!(address);outbound["server_port"]=json!(i.port);
 let bind=std::net::TcpListener::bind("127.0.0.1:0")?;
 let port=bind.local_addr()?.port();let password=secret();
 let config=json!({"log":{"disabled":true},"inbounds":[{"type":"http","listen":"127.0.0.1","listen_port":port,"users":[{"username":"probe","password":password}]}],"outbounds":[outbound]});
 let path=format!("probe-{}.json",id());
 let file=Temp(path.clone());
 fs::write(&path,serde_json::to_vec(&config)?)?;
 fs::set_permissions(&path,fs::Permissions::from_mode(0o600))?;
 let uid=Command::new("id").args(["-u","nodesubcore"]).output()?;
 let gid=Command::new("id").args(["-g","nodesubcore"]).output()?;
 let parse=|v:&[u8]|->Result<u32>{let n=std::str::from_utf8(v)?.trim().parse()?;ensure!(n!=0,"禁止使用 root");Ok(n)};
 let (uid,gid)=(parse(&uid.stdout)?,parse(&gid.stdout)?);
 std::os::unix::fs::chown(&path,Some(uid),Some(gid))?;
 let proxy=reqwest::Proxy::https(format!("http://127.0.0.1:{port}"))?.basic_auth("probe",&password);
 let client=reqwest::Client::builder().no_proxy().proxy(proxy).redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(6)).build()?;
 drop(bind);
 let mut child=tokio::process::Command::new(CORE).args(["run","-c",&path]).uid(uid).gid(gid)
  .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).kill_on_drop(true).spawn()?;
 sleep(Duration::from_millis(500)).await;
 ensure!(child.try_wait()?.is_none(),"检查进程未就绪");
 let start=std::time::Instant::now();
 let result=client.get("https://cp.cloudflare.com/generate_204").send().await;
 let elapsed=start.elapsed().as_millis() as i64;
 let _=child.kill().await;drop(file);
 ensure!(result?.status()==204,"目标没有返回 204");
 Ok(elapsed)
}
struct Temp(String);
impl Drop for Temp{
 fn drop(&mut self){let _=fs::remove_file(&self.0);}
}
pub async fn sample(plan:Plan)->Sample{
 let mut sample=Sample::default();
 for (i,users,_) in plan.entries{
  if let Some(a)=users.first(){
   let result=one(&i,a).await.unwrap_or(-1);
   sample.latency.insert(i.port.to_string(),result);
  }
 }
 sample.at=now();sample
}
