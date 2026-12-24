use super::*;
use anyhow::Result;
use sha2::Digest;
use tokio::fs;
static DOWNLOAD:tokio::sync::Mutex<()>=tokio::sync::Mutex::const_new(());

async fn read(client:&reqwest::Client,url:&str,max:usize)->Result<Vec<u8>>{
 let mut res=client.get(url).send().await?.error_for_status()?;
 let mut data=Vec::new();
 while let Some(bytes)=res.chunk().await?{
  ensure!(data.len()+bytes.len()<=max,"下载超限");data.extend_from_slice(&bytes)
 }
 Ok(data)
}

/// Prepare a core release package into /data/releases/{core}-{tag}-{arch}.binpkg
pub async fn prepare(State(app):State<Shared>,h:HeaderMap,Path((tag,arch)):Path<(String,String)>,Query(q):Query<std::collections::HashMap<String,String>>)->Response{
 if !app.lock().unwrap().allowed(&h){return denied()}
 let core=q.get("core").map(|s|s.as_str()).unwrap_or(cores::CORE_BIAO).to_string();
 match cache_core(&core,&tag,&arch).await{
  Ok(d)=>Json(json!({"digest":d,"core":core,"tag":tag,"arch":arch})).into_response(),
  Err(e)=>{
   eprintln!("cache prepare failed: {e:#}");
   (StatusCode::BAD_GATEWAY,"下载失败，请检查正式版本、架构、GitHub 配额和发布摘要").into_response()
  }
 }
}

pub async fn fetch(State(app):State<Shared>,h:HeaderMap,Path((key,tag,arch)):Path<(String,String,String)>,Query(q):Query<std::collections::HashMap<String,String>>)->Response{
 let token=hash(h.get("authorization").and_then(|v|v.to_str().ok()).unwrap_or(""));
 let core=q.get("core").map(|s|s.as_str()).unwrap_or(cores::CORE_BIAO).to_string();
 let ok={
  let app=app.lock().unwrap();
  app.data.machines.get(&key).is_some_and(|m|{
   let mcore=if m.core.is_empty(){cores::CORE_BIAO}else{m.core.as_str()};
   m.auth==token&&!m.blocked&&m.release==tag&&mcore==core
  })
 };
 if !ok{return denied()}
 let Ok(file)=cores::cache_filename(&core,&tag,&arch)else{return StatusCode::NOT_FOUND.into_response()};
 match fs::read(format!("/data/releases/{file}")).await{Ok(b)=>b.into_response(),Err(_)=>StatusCode::NOT_FOUND.into_response()}
}

async fn cache_core(core:&str,tag:&str,arch:&str)->Result<String>{
 ensure!(cores::valid_core(core),"核心无效");
 let file=cores::cache_filename(core,tag,arch)?;
 let _lock=DOWNLOAD.lock().await;
 let client=reqwest::Client::builder().https_only(true).timeout(Duration::from_secs(180)).user_agent("NodeSub-Controller/1").build()?;
 let (owner,repo)=cores::release_repo(core)?;
 let meta:Value=serde_json::from_slice(&read(&client,&format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}"),1_000_000).await?)?;
 ensure!(meta["draft"]==false&&meta["prerelease"]==false&&meta["tag_name"]==tag,"不是正式版本");
 let asset=cores::release_asset(core,arch)?;
 // Prefer GitHub asset digest; fall back to pinned digest for this known stable.
 let checksum=meta["assets"].as_array().context("发布信息")?.iter()
  .find(|a|a["name"]==asset)
  .and_then(|a|a["digest"].as_str())
  .and_then(|s|s.strip_prefix("sha256:"))
  .or_else(||cores::pinned_digest(core,arch))
  .context("没有对应架构或摘要")?
  .to_string();
 let dir="/data/releases";
 fs::create_dir_all(dir).await?;
 let path=format!("{dir}/{file}");
 let valid=|bytes:&[u8]|format!("{:x}",sha2::Sha256::digest(bytes))==checksum;
 if fs::read(&path).await.is_ok_and(|b|valid(&b)){return Ok(checksum)}
 let url=format!("https://github.com/{owner}/{repo}/releases/download/{tag}/{asset}");
 let blob=read(&client,&url,120_000_000).await?;
 ensure!(valid(&blob),"摘要不符");
 fs::write(format!("{path}.part"),&blob).await?;
 fs::rename(format!("{path}.part"),&path).await?;
 Ok(checksum)
}
