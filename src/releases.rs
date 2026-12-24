use super::*;
use sha2::{Digest,Sha256};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;

fn digest(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
fn arch()->Result<&'static str>{
 Ok(match std::env::consts::ARCH{"x86_64"=>"amd64","aarch64"=>"arm64",_=>anyhow::bail!("架构不支持")})
}
async fn bytes(client:&reqwest::Client,url:&str,limit:usize)->Result<Vec<u8>>{
 let mut response=client.get(url).send().await?.error_for_status()?;
 let mut buf=Vec::new();
 while let Some(chunk)=response.chunk().await?{
  ensure!(buf.len()+chunk.len()<=limit,"发布文件超出大小限制");
  buf.extend_from_slice(&chunk);
 }
 Ok(buf)
}
fn active_core(plan_core:&str)->String{
 if plan_core.is_empty(){cores::CORE_BIAO.to_string()}else{plan_core.to_string()}
}
fn core_bin(core:&str)->String{format!("bin/{}",cores::binary_name(core))}

async fn cached(core:&str,tag:&str,arch:&str)->Result<Option<Vec<u8>>>{
 let pins=match fs::read_to_string("release-pins"){
  Ok(txt)=>txt,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.into())
 };
 let file=cores::cache_filename(core,tag,arch)?;
 let pin=pins.lines().find_map(|line|{
  let mut s=line.split_whitespace();
  let sum=s.next()?;if s.next()==Some(file.as_str()){Some(sum)}else{None}
 });
 let Some(expected)=pin else{return Ok(None)};
 let endpoint=fs::read_to_string("endpoint")?;
 let (host,key)=endpoint.trim().strip_prefix("wss://").context("主控地址错误")?.split_once("/ws/").context("注册地址错误")?;
 let token=fs::read_to_string("token")?;
 let pinned_client=reqwest::Client::builder().https_only(true).no_proxy().timeout(Duration::from_secs(55)).redirect(reqwest::redirect::Policy::none()).build()?;
 let mut res=pinned_client.get(format!("https://{host}/release/{key}/{tag}/{arch}?core={core}")).header("Authorization",token.trim()).send().await?.error_for_status()?;
 let mut blob=vec![];
 while let Some(chunk)=res.chunk().await?{
  ensure!(blob.len()+chunk.len()<=120_000_000,"缓存超限");blob.extend_from_slice(&chunk)
 }
 ensure!(digest(&blob)==expected,"缓存与本地授权摘要不符");Ok(Some(blob))
}

fn extract_binary(core:&str,arch:&str,blob:&[u8])->Result<Vec<u8>>{
 let want=match core{
  cores::CORE_XRAY=>"xray",
  cores::CORE_SING=>"sing-box",
  _=>"biao-box",
 };
 let mut bin=Vec::new();
 if core==cores::CORE_XRAY{
  let mut zip=zip::ZipArchive::new(std::io::Cursor::new(blob))?;
  for i in 0..zip.len().min(80){
   let mut entry=zip.by_index(i)?;
   if entry.is_file(){
    let name=entry.name().rsplit('/').next().unwrap_or("").to_string();
    if name==want{
     entry.take(200_000_001).read_to_end(&mut bin)?;
     break;
    }
   }
  }
 }else{
  let mut archive=tar::Archive::new(flate2::read::GzDecoder::new(blob));
  for entry in archive.entries()?.take(80){
   let mut entry=entry?;
   if entry.header().entry_type().is_file(){
    let name=entry.path()?.file_name().and_then(|s|s.to_str()).unwrap_or("").to_string();
    if name==want{
     entry.take(200_000_001).read_to_end(&mut bin)?;
     break;
    }
   }
  }
 }
 ensure!(!bin.is_empty(),"发布包缺少核心");
 let marker=match core{cores::CORE_XRAY=>b"Xray" as &[u8],cores::CORE_SING=>b"sing-box" as &[u8],_=>b"Biao-Box" as &[u8]};
 ensure!(bin.windows(marker.len()).any(|w|w==marker),"核心二进制与类型不符");
 ensure!(bin.len()<=200_000_000&&bin.starts_with(b"ELF")&&bin.len()>20&&u16::from_le_bytes([bin[18],bin[19]])==(if arch=="amd64"{62}else{183}),"核心格式错误");
 Ok(bin)
}

async fn download(core:&str,tag:&str)->Result<Vec<u8>>{
 ensure!(cores::valid_core(core),"核心无效");
 ensure!(valid_tag(tag),"版本号无效");
 let arch=arch()?;
 let client=reqwest::Client::builder().https_only(true).no_proxy().timeout(Duration::from_secs(90)).user_agent("NodeSub-Release/1").build()?;
 let blob=if let Some(blob)=cached(core,tag,arch).await?{blob}else{
  let (owner,repo)=cores::release_repo(core)?;
  let metadata:serde_json::Value=serde_json::from_slice(&bytes(&client,&format!("https://api.github.com/repos/{owner}/{repo}/releases/tags/{tag}"),1_000_000).await?)?;
  ensure!(metadata["tag_name"]==tag && metadata["draft"]==false&&metadata["prerelease"]==false,"仅允许正式版本");
  let name=cores::release_asset(core,arch)?;
  let asset=metadata["assets"].as_array().context("发布信息")?.iter().find(|x|x["name"]==name).context("未提供当前架构")?;
  let expected=asset["digest"].as_str().and_then(|s|s.strip_prefix("sha256:"))
   .or_else(||cores::pinned_digest(core,arch))
   .context("发布缺少 SHA256")?;
  let blob=bytes(&client,&format!("https://github.com/{owner}/{repo}/releases/download/{tag}/{name}"),120_000_000).await?;
  ensure!(digest(&blob)==expected,"发布校验失败");
  blob
 };
 extract_binary(core,arch,&blob)
}

pub fn tags()->Result<String>{
 use std::os::unix::process::CommandExt;
 let core=fs::read_to_string("core.kind").unwrap_or_else(|_|cores::CORE_BIAO.into());
 let core=core.trim().to_string();
 let bin=core_bin(&core);
 let (uid,gid)=account()?;
 let out=Command::new(&bin).uid(uid).gid(gid).arg("version").output()?;
 ensure!(out.status.success(),"读取版本失败");
 let text=String::from_utf8(out.stdout)?;
 ensure!(cores::version_ok(&core,&text),"核心类型与二进制不符");
 Ok(text)
}

fn swap(core:&str,data:&[u8])->Result<()>{
 let path="bin/.candidate-core";
 save(path,data)?;
 fs::set_permissions(path,fs::Permissions::from_mode(0o755))?;
 let dest=core_bin(core);
 fs::rename(path,&dest)?;
 fs::File::open("bin")?.sync_all()?;
 save("core.kind",core.as_bytes())?;
 fs::set_permissions("core.kind",fs::Permissions::from_mode(0o644))?;
 Ok(())
}

pub fn recover()->Result<()>{
 if Path::new("bin/.transaction").exists(){
  let core=fs::read_to_string("core.kind").unwrap_or_else(|_|cores::CORE_BIAO.into());
  swap(core.trim(),&fs::read("bin/.transaction")?)?;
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
 let core=active_core(&p.core);
 let prev=fs::read_to_string("bin/.version").unwrap_or_default();
 let prev_core=fs::read_to_string("core.kind").unwrap_or_else(|_|cores::CORE_BIAO.into());
 let same=prev==p.release && prev_core.trim()==core;
 if same{return l.apply(p,id,&tags()?).await}
 ensure!(Path::new("core.json").exists()||prev.is_empty(),"请先完成初次绑定后再升级");
 let dest=core_bin(&core);
 let old=if Path::new(&dest).exists(){fs::read(&dest)?}else if Path::new(CORE).exists(){fs::read(CORE)?}else{vec![]};
 if !old.is_empty() && !Path::new("bin/.initial").exists(){save("bin/.initial",&old)?;}
 let next=if p.release.is_empty(){
  fs::read("bin/.initial").unwrap_or(old.clone())
 }else{download(&core,&p.release).await?};
 if Path::new("core.json").exists(){save("bin/.old-config",&fs::read("core.json")?)?;}
 save("bin/.old-version",prev.as_bytes())?;
 if !old.is_empty(){save("bin/.transaction",&old)?;}
 let before=l.clone();
 let result=async{
  swap(&core,&next)?;
  let info=tags()?;
  if !p.release.is_empty(){
   // Accept either "Biao-Box version X" / "sing-box version X" / "Xray X"
   let ver=p.release.trim_start_matches('v');
   ensure!(info.contains(ver),"版本不符");
  }
  l.applied.clear();l.apply(p,id,&info).await?;
  save("bin/.version",p.release.as_bytes())?;
  let _=fs::remove_file("bin/.transaction");
  Ok::<_,anyhow::Error>(())
 }.await;
 if result.is_err(){
  recover()?;l.applied=before.applied;l.config_hash=before.config_hash;l.port=before.port;l.persist()?;save("bin/.version",prev.as_bytes())?;
 }
 result
}
