use super::*;
use sha2::{Digest,Sha256};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;

const ORIGIN:&str="https://api.github.com/repos/0xdabiaoge/sblite-core/releases/tags";
fn digest(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
async fn bytes(client:&reqwest::Client,url:&str,limit:usize)->Result<Vec<u8>>{
 let mut response=client.get(url).send().await?.error_for_status()?;
 let mut buf=Vec::new();
 while let Some(chunk)=response.chunk().await?{
  ensure!(buf.len()+chunk.len()<=limit,"发布文件超出大小限制");
  buf.extend_from_slice(&chunk);
 }
 Ok(buf)
}
async fn cached(tag:&str,arch:&str)->Result<Option<Vec<u8>>>{
 let pins=match fs::read_to_string("release-pins"){
  Ok(txt)=>txt,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.into())
 };
 let file=format!("biao-box-{tag}-{arch}.tar.gz");
 let pin=pins.lines().find_map(|line|{
  let mut s=line.split_whitespace();
  let sum=s.next()?;if s.next()==Some(file.as_str()){Some(sum)}else{None}
 });
 let Some(expected)=pin else{return Ok(None)};
 let endpoint=fs::read_to_string("endpoint")?;
 let (host,key)=endpoint.trim().strip_prefix("wss://").context("主控地址错误")?.split_once("/ws/").context("注册地址错误")?;
 let token=fs::read_to_string("token")?;
 let pinned_client=reqwest::Client::builder().https_only(true).no_proxy().timeout(Duration::from_secs(55)).redirect(reqwest::redirect::Policy::none()).build()?;
 let mut res=pinned_client.get(format!("https://{host}/release/{key}/{tag}/{arch}")).header("Authorization",token.trim()).send().await?.error_for_status()?;
 let mut blob=vec![];
 while let Some(chunk)=res.chunk().await?{
  ensure!(blob.len()+chunk.len()<=100_000_000,"缓存超限");blob.extend_from_slice(&chunk)
 }
 ensure!(digest(&blob)==expected,"缓存与本地授权摘要不符");Ok(Some(blob))
}
async fn download(tag:&str)->Result<Vec<u8>>{
 ensure!(valid_tag(tag),"版本号无效");
 let arch=match std::env::consts::ARCH{"x86_64"=>"amd64","aarch64"=>"arm64",_=>anyhow::bail!("架构不支持")};
 let client=reqwest::Client::builder().https_only(true).no_proxy().timeout(Duration::from_secs(55)).user_agent("NodeSub-Release/1").build()?;
 let blob=if let Some(blob)=cached(tag,arch).await?{blob}else{
 let metadata:serde_json::Value=serde_json::from_slice(&bytes(&client,&format!("{ORIGIN}/{tag}"),1_000_000).await?)?;
 ensure!(metadata["tag_name"]==tag && metadata["draft"]==false&&metadata["prerelease"]==false,"仅允许正式版本");
 let name=format!("biao-box-linux-{arch}.tar.gz");
 let asset=metadata["assets"].as_array().context("发布信息")?.iter().find(|x|x["name"]==name).context("未提供当前架构")?;
 let expected=asset["digest"].as_str().and_then(|s|s.strip_prefix("sha256:")).context("发布缺少 SHA256")?;
 let blob=bytes(&client,&format!("https://github.com/0xdabiaoge/sblite-core/releases/download/{tag}/{name}"),100_000_000).await?;
 ensure!(digest(&blob)==expected,"发布校验失败");
 blob};
 let mut archive=tar::Archive::new(flate2::read::GzDecoder::new(&blob[..]));
 for entry in archive.entries()?.take(50){
  let entry=entry?;
  if entry.header().entry_type().is_file() && entry.path()?.file_name().and_then(|s|s.to_str())==Some("biao-box"){
   let mut bin=Vec::new();entry.take(200_000_001).read_to_end(&mut bin)?;
   ensure!(bin.len()<=200_000_000&&bin.starts_with(b"\x7fELF\x02\x01")&&bin.len()>20&&u16::from_le_bytes([bin[18],bin[19]])==(if arch=="amd64"{62}else{183}),"核心格式错误");return Ok(bin)
  }
 }
 anyhow::bail!("发布包缺少核心")
}
pub fn tags()->Result<String>{
 use std::os::unix::process::CommandExt;
 let (uid,gid)=account()?;
 let out=Command::new(CORE).uid(uid).gid(gid).arg("version").output()?;
 ensure!(out.status.success(),"读取版本失败");let text=String::from_utf8(out.stdout)?;
 ensure!(text.starts_with("Biao-Box version "),"非 Biao-Box 核心");Ok(text)
}
fn swap(data:&[u8])->Result<()>{
 let path="bin/.candidate-core";
 save(path,data)?;
 fs::set_permissions(path,fs::Permissions::from_mode(0o755))?;
 fs::rename(path,CORE)?;fs::File::open("bin")?.sync_all()?;Ok(())
}
pub fn recover()->Result<()>{
 if Path::new("bin/.transaction").exists(){
  swap(&fs::read("bin/.transaction")?)?;
  save("bin/.version",&fs::read("bin/.old-version")?)?;
  if let Ok(raw)=fs::read("ledger.json"){
   let mut ledger:Ledger=serde_json::from_slice(&raw)?;
   ledger.applied.clear();ledger.persist()?;
  }
  if Path::new("bin/.old-config").exists(){save("core.json",&fs::read("bin/.old-config")?)?;}
  if Path::new("core.json").exists(){service("restart")?}
  fs::remove_file("bin/.transaction")?;
 }
 Ok(())
}
pub async fn deploy(l:&mut Ledger,p:&Plan,id:String)->Result<()>{
 let prev=fs::read_to_string("bin/.version").unwrap_or_default();
 if prev==p.release{return l.apply(p,id,&tags()?).await}
 ensure!(Path::new("core.json").exists(),"请先完成初次绑定后再升级");
 let old=fs::read(CORE)?;
 if !Path::new("bin/.initial").exists(){save("bin/.initial",&old)?;}
 let next=if p.release.is_empty(){fs::read("bin/.initial")?}else{download(&p.release).await?};
 save("bin/.old-config",&fs::read("core.json")?)?;
 save("bin/.old-version",prev.as_bytes())?;
 save("bin/.transaction",&old)?;
 let before=l.clone();
 let result=async{
  swap(&next)?;
  let info=tags()?;
  if !p.release.is_empty(){ensure!(info.lines().next().and_then(|s|s.split_whitespace().last())==Some(&p.release[1..]),"版本不符")}
  l.applied.clear();l.apply(p,id,&info).await?;
  save("bin/.version",p.release.as_bytes())?;
  fs::remove_file("bin/.transaction")?;
  Ok::<_,anyhow::Error>(())
 }.await;
 if result.is_err(){
  recover()?;l.applied=before.applied;l.config_hash=before.config_hash;l.port=before.port;l.persist()?;save("bin/.version",prev.as_bytes())?;
 }
 result
}
