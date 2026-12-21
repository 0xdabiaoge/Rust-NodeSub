use super::*;
use std::collections::BTreeSet;

// The destination is supplied by the operator at deployment, never by an Agent.
pub async fn run(app:Shared){
 let Some(url)=env::var("ALERT_WEBHOOK").ok().and_then(|v|url::Url::parse(&v).ok()).filter(|v|v.scheme()=="https") else{return};
 let Ok(client)=reqwest::Client::builder().https_only(true).no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(8)).build() else{return};
 let mut sent=BTreeSet::new();
 loop{
  tokio::time::sleep(Duration::from_secs(60)).await;
  let active={
   let a=app.lock().unwrap();let mut events=BTreeSet::new();
   for (id,m) in &a.data.machines{
    if m.blocked||m.seen==0{continue}
    if m.seen<now()-150{events.insert((id.clone(),"offline"));continue}
    if m.stats!=0&&!m.metering{events.insert((id.clone(),"metering"));}
    if m.status.starts_with("配置失败"){events.insert((id.clone(),"apply"));}
    if m.certificates.values().any(|s|s.starts_with("30 ")||s.starts_with("24 ")){events.insert((id.clone(),"certificate"));}
    if m.failures.values().any(|n|*n>=3){events.insert((id.clone(),"listener"));}
    if m.latency.values().any(|n|*n<0){events.insert((id.clone(),"probe"));}
   }
   for (id,s) in &a.data.sources{
    if s["status"].as_str().is_some_and(|t|t.contains("失败")||t.contains("骤减")){events.insert((id.clone(),"source"));}
   }
   events
  };
  if sent==active{continue}
  let body=json!({"time":now(),"alerts":active.difference(&sent).collect::<Vec<_>>(),"resolved":sent.difference(&active).collect::<Vec<_>>()});
  if client.post(url.clone()).header("Content-Type","application/json").body(body.to_string()).send().await.is_ok_and(|r|r.status().is_success()){sent=active}
 }
}
