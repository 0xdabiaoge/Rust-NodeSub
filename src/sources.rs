use super::*;
use anyhow::Result;
use std::net::{IpAddr,SocketAddr};
pub use crate::codec::parse;
pub fn allowed(raw:&str)->Result<url::Url>{
 let u=url::Url::parse(raw)?;let host=u.domain().context("需要域名")?;
 ensure!(u.scheme()=="https"&&u.port_or_known_default()==Some(443)&&u.username().is_empty()&&u.password().is_none()
 &&env::var("SOURCE_HOSTS").unwrap_or_default().split(',').any(|s|s.trim().eq_ignore_ascii_case(host)),"仅允许 SOURCE_HOSTS 中列出的 HTTPS 域名");
 Ok(u)
}
fn public(ip:IpAddr)->bool{
 match ip{
  IpAddr::V4(v)=>{
   let [a,b,_,_]=v.octets();
   !(v.is_loopback()||v.is_private()||v.is_link_local()||v.is_documentation()||a==0||a>=224||
    (a==100&&(64..128).contains(&b))||(a==192&&b==0)||(a==198&&(b==18||b==19)))
  }
  IpAddr::V6(v)=>{let s=v.segments();(0x2000..0x4000).contains(&s[0])&&!matches!(s[0],0x2001|0x2002)}
 }
}
async fn fetch(raw:&str)->Result<Vec<String>>{
 let url=allowed(raw)?;let host=url.domain().unwrap();
 let ips:Vec<SocketAddr>=tokio::net::lookup_host((host,443)).await?.collect();
 ensure!(!ips.is_empty()&&ips.iter().all(|s|public(s.ip())),"非公网地址");
 let client=reqwest::Client::builder().no_proxy().https_only(true).redirect(reqwest::redirect::Policy::none())
 .resolve_to_addrs(host,&ips).timeout(Duration::from_secs(20)).build()?;
 let mut response=client.get(url).send().await?;
 ensure!(response.status().is_success(),"请求失败");
 let mut body=vec![];while let Some(chunk)=response.chunk().await?{
  ensure!(body.len()+chunk.len()<=2_000_000,"响应过大");body.extend_from_slice(&chunk);
 }
 parse(std::str::from_utf8(&body)?)
}
pub fn commit(src:&mut Value,new:Value){
 src["generation"]=json!(id());
 if src["count"].as_u64().unwrap_or(0)>0&&src["lines"]!=new{let old=src["lines"].take();src["previous"]=old}
 src["count"]=json!(new.as_array().map(Vec::len).unwrap_or(0));
 src["lines"]=new;src["pending"]=Value::Null;src["status"]=json!("已更新");
}
pub async fn worker(app:Shared){
 loop{
  tokio::time::sleep(Duration::from_secs(5)).await;
  let jobs:Vec<_>={
   let mut a=app.lock().unwrap();
   if a.data.month!=chrono::Utc::now().format("%Y-%m").to_string(){
    if a.change(|_|Ok(())).is_err(){eprintln!("月度结转保存失败");}
   }
   a.data.sources.iter().filter_map(|(k,s)|{
    let url=s["url"].as_str()?;
    (!url.is_empty()&&s["next"].as_i64().unwrap_or(0)<=now()).then(||(k.clone(),url.to_owned(),s["generation"].clone()))
   }).collect()
  };
  for (k,url,generation) in jobs{
   let result=tokio::time::timeout(Duration::from_secs(30),fetch(&url)).await;
   let _=app.lock().unwrap().change(|d|{
    let s=d.sources.get_mut(&k).context("来源不存在")?;
    ensure!(s["generation"]==generation&&s["url"]==url,"来源已变更");
    s["next"]=json!(now()+s["interval"].as_i64().unwrap_or(21600));
    match result{
     Ok(Ok(lines)) if (lines.len() as u64)*2<s["count"].as_u64().unwrap_or(0)=>{
      s["status"]=json!(format!("骤减至 {} 条，待确认",lines.len()));s["pending"]=json!(lines);
     }
     Ok(Ok(lines))=>commit(s,json!(lines)),
     _=>{s["pending"]=Value::Null;s["status"]=json!("同步失败，保留原版本");}
    }
    Ok(())
   });
  }
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn deny_local(){for ip in ["127.0.0.1","10.0.0.1","169.254.169.254","::1","::ffff:127.0.0.1","fd00::1"]{assert!(!public(ip.parse().unwrap()))}}
 #[test]fn reject_html(){assert!(parse("<html>login</html>").is_err())}
 #[test]fn dedup(){let s="trojan://abc@example.org:443";assert_eq!(parse(&format!("{s}\n{s}")).unwrap().len(),1)}
}
