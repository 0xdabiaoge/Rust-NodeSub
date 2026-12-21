use super::*;
use anyhow::Result;
use sha2::Digest;
use tokio::fs;
const API:&str="https://api.github.com/repos/0xdabiaoge/sblite-core/releases/tags";
static DOWNLOAD:tokio::sync::Mutex<()>=tokio::sync::Mutex::const_new(());

fn filename(tag:&str,arch:&str)->Result<String>{
 ensure!(valid_tag(tag)&&matches!(arch,"amd64"|"arm64"),"版本或架构无效");
 Ok(format!("biao-box-{tag}-{arch}.tar.gz"))
}
async fn read(client:&reqwest::Client,url:&str,max:usize)->Result<Vec<u8>>{
 let mut res=client.get(url).send().await?.error_for_status()?;
 let mut data=Vec::new();
 while let Some(bytes)=res.chunk().await?{
  ensure!(data.len()+bytes.len()<=max,"下载超限");data.extend_from_slice(&bytes)
 }
 Ok(data)
}
async fn cache(tag:&str,arch:&str)->Result<String>{
 let file=filename(tag,arch)?;
 let _lock=DOWNLOAD.lock().await;
 let client=reqwest::Client::builder().https_only(true).timeout(Duration::from_secs(120)).user_agent("NodeSub-Controller/1").build()?;
 let meta:Value=serde_json::from_slice(&read(&client,&format!("{API}/{tag}"),1_000_000).await?)?;
 ensure!(meta["draft"]==false&&meta["prerelease"]==false&&meta["tag_name"]==tag,"不是正式版本");
 let name=format!("biao-box-linux-{arch}.tar.gz");
 let checksum=meta["assets"].as_array().context("发布信息")?.iter()
  .find(|a|a["name"]==name).and_then(|a|a["digest"].as_str()).and_then(|s|s.strip_prefix("sha256:")).context("没有对应架构或摘要")?;
 let dir="/data/releases";
 fs::create_dir_all(dir).await?;
 let path=format!("{dir}/{file}");
 let valid=|bytes:&[u8]|format!("{:x}",sha2::Sha256::digest(bytes))==checksum;
 if fs::read(&path).await.is_ok_and(|b|valid(&b)){return Ok(checksum.into())}
 let blob=read(&client,&format!("https://github.com/0xdabiaoge/sblite-core/releases/download/{tag}/{name}"),100_000_000).await?;
 ensure!(valid(&blob),"摘要不符");
 fs::write(format!("{path}.part"),blob).await?;
 fs::rename(format!("{path}.part"),path).await?;
 Ok(checksum.into())
}
pub async fn prepare(State(app):State<Shared>,h:HeaderMap,Path((tag,arch)):Path<(String,String)>)->Response{
 if !app.lock().unwrap().allowed(&h){return denied()}
 match cache(&tag,&arch).await{
  Ok(d)=>Json(json!({"digest":d})).into_response(),
  Err(_)=>(StatusCode::BAD_GATEWAY,"下载失败，请检查正式版本、架构、GitHub 配额和发布摘要").into_response()
 }
}
pub async fn fetch(State(app):State<Shared>,h:HeaderMap,Path((key,tag,arch)):Path<(String,String,String)>)->Response{
 let token=hash(h.get("authorization").and_then(|v|v.to_str().ok()).unwrap_or(""));
 if !app.lock().unwrap().data.machines.get(&key).is_some_and(|m|m.auth==token&&!m.blocked&&m.release==tag){return denied()}
 let Ok(file)=filename(&tag,&arch)else{return StatusCode::NOT_FOUND.into_response()};
 match fs::read(format!("/data/releases/{file}")).await{Ok(b)=>b.into_response(),Err(_)=>StatusCode::NOT_FOUND.into_response()}
}
