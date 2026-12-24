use super::*;
use anyhow::{bail,Result};
use percent_encoding::{percent_decode_str,utf8_percent_encode,NON_ALPHANUMERIC};
use base64::engine::general_purpose::{URL_SAFE_NO_PAD,STANDARD_NO_PAD,URL_SAFE};

fn decode64(s:&str)->Result<String>{
 for e in [&STANDARD,&URL_SAFE,&STANDARD_NO_PAD,&URL_SAFE_NO_PAD]{
  if let Ok(b)=e.decode(s){return Ok(String::from_utf8(b)?)}
 }
 bail!("Base64 无效")
}
fn decoded(s:&str)->String{percent_decode_str(s).decode_utf8_lossy().into_owned()}
fn enc(s:&str)->String{utf8_percent_encode(s,NON_ALPHANUMERIC).to_string()}
fn strval<'a>(v:&'a Value,k:&str)->&'a str{v[k].as_str().unwrap_or_default()}
fn number(v:&Value)->Result<u16>{
 let n=v.as_u64().and_then(|x|u16::try_from(x).ok()).or_else(||v.as_str()?.parse().ok()).context("端口无效")?;
 ensure!(n!=0,"端口为零");Ok(n)
}
fn pick<'a>(v:&'a Value,keys:&[&str])->&'a str{
 keys.iter().find_map(|k|v[*k].as_str().filter(|s|!s.is_empty())).unwrap_or("")
}
fn supported(obj:&Value,allow:&str)->Result<()>{
 if let Some(fields)=obj.as_object(){
  for name in fields.keys(){
   ensure!(allow.split_ascii_whitespace().any(|x|x==name),"包含暂不能安全转换的字段，请使用原始 URI");
  }
 }
 Ok(())
}
fn translate(v:&Value)->Result<String>{
 supported(v,"name tag type server port server_port tls uuid password username cipher method security alterId alter_id flow network transport ws-opts grpc-opts xhttp-opts reality-opts skip-cert-verify udp sni servername client-fingerprint alpn")?;
 supported(&v["tls"],"enabled server_name insecure alpn reality utls")?;
 supported(&v["tls"]["reality"],"enabled public_key short_id")?;
 supported(&v["tls"]["utls"],"enabled fingerprint")?;
 supported(&v["reality-opts"],"public-key short-id")?;
 ensure!(v["udp"]!=false,"无法在 URI 保留禁用 UDP 的限制");
 ensure!(v["tls"].is_null()||v["tls"].is_boolean()||v["tls"].is_object(),"TLS 字段无效");
 let kind=match strval(v,"type"){"shadowsocks"=>"ss","socks"=>"socks5",s=>s};
 let name=pick(v,&["name","tag"]);let host=strval(v,"server");
 ensure!(valid_host(host),"服务器地址无效");
 let host=if host.contains(':'){format!("[{host}]")}else{host.to_string()};
 let port=number(v.get("server_port").unwrap_or(&v["port"]))?;
 let tls=&v["tls"];
 let sni=pick(v,&["servername","sni"]);
 let sni=if sni.is_empty(){strval(tls,"server_name")}else{sni};
 let pk=pick(&tls["reality"],&["public_key"]);
 let pk=if pk.is_empty(){strval(&v["reality-opts"],"public-key")}else{pk};
 let sid=pick(&tls["reality"],&["short_id"]);
 let sid=if sid.is_empty(){strval(&v["reality-opts"],"short-id")}else{sid};
 let tr=&v["transport"];
 let network=if tr.is_object(){strval(tr,"type")}else{strval(v,"network")};
 let network=if network.is_empty(){"tcp"}else{network};
 let opts=if tr.is_object(){tr}else{&v[format!("{network}-opts")]};
 supported(opts,"type path host mode headers service_name grpc-service-name")?;
 supported(&opts["headers"],"Host host")?;
 ensure!(!opts["host"].is_array()&&!opts["headers"]["Host"].is_array(),"暂不支持多个 Host");
 let path=strval(opts,"path");
 let header=if let Some(s)=opts["host"].as_str(){s}else{pick(&opts["headers"],&["Host","host"])};
 let security=if !pk.is_empty(){"reality"}else if tls==true||tls["enabled"]==true||kind=="trojan"{"tls"}else{"none"};
 let fp=if let Some(s)=tls["utls"]["fingerprint"].as_str(){s}else{strval(v,"client-fingerprint")};
 ensure!(opts.get("download_settings").is_none()&&opts.get("xmux").is_none()&&v.get("obfs").is_none()&&v.get("multiplex").is_none(),"高级传输参数请使用原始 URI");
 let insecure=tls["insecure"]==true||v["skip-cert-verify"]==true;
 ensure!(tls["reality"]["enabled"]!=true||!pk.is_empty(),"Reality 公钥缺失");
 ensure!(pk.is_empty()||tls["reality"]["enabled"]!=false,"Reality 显式关闭，不能重写");
 ensure!(tls["utls"]["enabled"]!=false||fp.is_empty(),"uTLS 已关闭");
 ensure!(tls["alpn"].is_null()||tls["alpn"].is_array(),"ALPN 需要数组");
 ensure!(v["alpn"].is_null()||v["alpn"].is_array(),"ALPN 需要数组");
 let uuid=strval(v,"uuid");let pass=strval(v,"password");
 ensure!(v.get("plugin").is_none()&&v.get("detour").is_none()&&v.get("dialer-proxy").is_none()&&tls.get("certificate").is_none()&&tls.get("certificate_path").is_none()&&tls.get("certificate_public_key_sha256").is_none()&&v.get("fingerprint").is_none(),"不支持的证书、链式或插件参数");
 ensure!(matches!(network,"tcp"|"ws"|"xhttp"|"grpc"),"无法转换此传输方式");
 if kind=="vmess"{
  ensure!(!insecure&&pk.is_empty()&&matches!(network,"tcp"|"ws")&&fp.is_empty()&&tls["alpn"].is_null()&&v["alpn"].is_null(),"VMess 安全参数不支持");
  let vm=json!({"v":"2","ps":name,"add":host.trim_matches(&['[',']'][..]),"port":port,"id":uuid,"aid":v["alterId"].as_u64().or(v["alter_id"].as_u64()).unwrap_or(0),"scy":match pick(v,&["cipher","security"]){""=>"aes-128-gcm",x=>x},"net":network,"type":"none","host":header,"path":path,"tls":if security=="tls"{"tls"}else{""},"sni":sni});
  return Ok(format!("vmess://{}",STANDARD.encode(vm.to_string())))
 }
 let auth=match kind{
  "vless"=>enc(uuid),"tuic"=>format!("{}:{}",enc(uuid),enc(pass)),
  "ss"=>URL_SAFE_NO_PAD.encode(format!("{}:{pass}",pick(v,&["method","cipher"]))),
  "socks5"=>format!("{}:{}",enc(strval(v,"username")),enc(pass)),
  "trojan"|"hysteria2"|"anytls"=>enc(pass),_=>bail!("不支持的协议 {kind}")
 };
 ensure!(!auth.is_empty(),"缺少用户身份");
 let mut url=url::Url::parse(&format!("{kind}://{auth}@{host}:{port}"))?;
 if !matches!(kind,"ss"|"socks5"){
  let mut q=url.query_pairs_mut();
  if matches!(kind,"vless"|"trojan"){
   q.append_pair("security",security).append_pair("type",network);
   if kind=="vless"{q.append_pair("encryption","none");}
  }
  for (k,val) in [("sni",sni),("pbk",pk),("sid",sid),("path",path),("host",header),("flow",strval(v,"flow")),("mode",strval(opts,"mode")),("serviceName",pick(opts,&["service_name","grpc-service-name"])),("fp",fp)]{
   if !val.is_empty(){q.append_pair(k,val);}
  }
  if insecure{q.append_pair("insecure","1");}
  if let Some(a)=tls.get("alpn").or_else(||v.get("alpn")).and_then(Value::as_array){
   q.append_pair("alpn",&a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","));
  }
 }
 url.set_fragment(Some(&enc(name)));Ok(url.to_string())
}
pub fn parse(raw:&str)->Result<Vec<String>>{
 ensure!(raw.len()<=2_000_000,"订阅过大");
 let text=raw.trim_start_matches('\u{feff}').trim();
 let lines=if text.starts_with('{')||text.lines().any(|l|l.starts_with("proxies:")){
  let doc:Value=if text.starts_with('{'){serde_json::from_str(text)?}else{
   ensure!(!text.split_whitespace().any(|part|part.starts_with('&')||part.starts_with('*')),"不支持 YAML 锚点与别名");
   serde_yaml::from_str(text)?
  };
  let list=doc.get("proxies").or_else(||doc.get("outbounds")).and_then(Value::as_array).context("缺少 proxies / outbounds")?;
  ensure!(list.len()<=10000,"节点数量超限");
  list.iter().filter(|n|!matches!(strval(n,"type"),"direct"|"block"|"dns"|"selector"|"urltest")).map(translate).collect::<Result<Vec<_>>>()?
 }else{
  let body=if text.contains("://"){text.to_owned()}else{decode64(&text.split_whitespace().collect::<String>())?};
  body.lines().map(str::trim).filter(|s|!s.is_empty()).take(10001).map(String::from).collect()
 };
 let mut seen=std::collections::HashSet::new();let mut result=vec![];
 for line in lines{
  ensure!(line.len()<=16384&&result.len()<10000,"订阅过大");
  let scheme=line.split_once("://").context("链接格式错误")?.0;
  ensure!(matches!(scheme,"ss"|"vless"|"vmess"|"trojan"|"hysteria2"|"hy2"|"tuic"|"anytls"|"socks5"),"未知协议");
  if scheme!="vmess"{
   ensure!(!line.chars().any(char::is_control),"节点链接包含控制字符");
   let u=url::Url::parse(&line)?;
   ensure!(u.host_str().is_some_and(|v|valid_host(v.trim_matches(&['[',']'][..])))&&u.port().is_some_and(|n|n>0),"缺少有效主机或端口");
   ensure!(scheme=="socks5"||!u.username().is_empty(),"缺少凭据");
   ensure!(scheme!="tuic"||u.password().is_some_and(|v|!v.is_empty()),"TUIC 缺少密码");
  }else{
   let doc:Value=serde_json::from_str(&decode64(line.trim_start_matches("vmess://"))?)?;
   number(&doc["port"])?;
   ensure!(valid_host(strval(&doc,"add"))&&!strval(&doc,"id").is_empty(),"无效 VMess");
  }
  if seen.insert(line.clone()){result.push(line)}
 }
 ensure!(!result.is_empty(),"空订阅");Ok(result)
}
pub struct Node{pub line:String,pub name:String,pub sing:Value,pub clash:Value,pub tags:String}
impl Node{
 pub fn rename(&mut self,n:&str){
  self.sing["tag"]=json!(n);self.clash["name"]=json!(n);self.name=n.to_owned();
  if let Some(vm)=self.line.strip_prefix("vmess://"){
   if let Ok(mut v)=decode64(vm).and_then(|s|Ok(serde_json::from_str::<Value>(&s)?)){
    if v.is_object(){v["ps"]=json!(n);self.line=format!("vmess://{}",STANDARD.encode(v.to_string()));}
   }
  }else{self.line=format!("{}#{}",self.line.split('#').next().unwrap_or(""),enc(n))}
 }
}
pub fn convert(line:&str)->Result<Node>{
 if let Some(s)=line.strip_prefix("vmess://"){
  let v:Value=serde_json::from_str(&decode64(s)?)?;
  supported(&v,"v ps add port id aid scy net type host path tls sni")?;
  ensure!(matches!(strval(&v,"tls"),""|"tls"|"none")&&matches!(strval(&v,"type"),""|"none"),"VMess 未支持的安全或头部选项");
  let cipher=match strval(&v,"scy"){""=>"aes-128-gcm",s=>s};
  let port=number(&v["port"])?;let name=strval(&v,"ps");let net=strval(&v,"net");
  ensure!(matches!(net,""|"tcp"|"ws"),"VMess 仅支持 TCP / WS");
  let mut c=json!({"name":name,"type":"vmess","server":v["add"],"port":port,"uuid":v["id"],"cipher":cipher,"alterId":v["aid"].as_u64().or_else(||strval(&v,"aid").parse().ok()).unwrap_or(0),"tls":v["tls"]=="tls","servername":v["sni"]});
  let mut b=json!({"tag":name,"type":"vmess","server":v["add"],"server_port":port,"uuid":v["id"],"security":cipher,"alter_id":c["alterId"]});
  if c["tls"]==true{b["tls"]=json!({"enabled":true,"server_name":v["sni"]})}
  if net=="ws"{c["network"]=json!("ws");c["ws-opts"]=json!({"path":v["path"],"headers":{"Host":v["host"]}});b["transport"]=json!({"type":"ws","path":v["path"],"headers":{"Host":v["host"]}})}
  return Ok(Node{line:line.into(),name:name.into(),clash:c,sing:b,tags:String::new()})
 }
 let u=url::Url::parse(line)?;
 let host=u.host_str().context("地址缺失")?.trim_matches(&['[',']'][..]).to_owned();
 let port=u.port().context("端口缺失")?;
 let name=decoded(u.fragment().filter(|x|!x.is_empty()).unwrap_or(&host));
 let mut q=Map::new();
 for (key,value) in u.query_pairs().into_owned(){
  ensure!(matches!(key.as_str(),"security"|"type"|"sni"|"pbk"|"sid"|"fp"|"path"|"host"|"mode"|"serviceName"|"flow"|"encryption"|"alpn"|"insecure"|"allowInsecure"),"无法完整转换附加参数");
  ensure!(q.insert(key,value).is_none(),"查询字段重复");
 }
 let get=|key:&str|q.get(key).map(String::as_str).unwrap_or("");
 ensure!(matches!(get("security"),""|"none"|"tls"|"reality")&&matches!(get("encryption"),""|"none"),"未知安全参数");
 ensure!(get("type")!="xhttp"||get("flow").is_empty(),"XHTTP 不能使用 Vision");
 ensure!(get("security")=="reality"||(get("pbk").is_empty()&&get("sid").is_empty()),"Reality 参数冲突");
 let kind=match u.scheme(){"hy2"=>"hysteria2","ss"=>"shadowsocks","socks5"=>"socks",s=>s};
 ensure!(matches!(kind,"shadowsocks"|"socks"|"vless"|"trojan"|"hysteria2"|"tuic"|"anytls"),"未知协议");
 ensure!(get("plugin").is_empty()&&get("obfs").is_empty()&&get("extra").is_empty()&&get("pinSHA256").is_empty(),"存在无法转换的附加选项");
 let user=decoded(u.username());let pass=decoded(u.password().unwrap_or(""));
 ensure!(port!=0 && valid_host(&host) && (kind=="socks"||!user.is_empty()),"主机、端口或凭据无效");
 ensure!(kind!="tuic"||!pass.is_empty(),"TUIC 缺少密码");
 ensure!(matches!(kind,"socks"|"tuic"|"shadowsocks")||pass.is_empty(),"认证信息含未转义冒号");
 ensure!(!matches!(kind,"socks"|"shadowsocks")||q.is_empty(),"不支持附加选项");
 ensure!(kind!="trojan"||get("security")!="none","Trojan 明文配置不支持");
 let mut b=json!({"type":kind,"server":host,"server_port":port,"tag":name});
 let mut c=json!({"type":if kind=="shadowsocks"{"ss"}else if kind=="socks"{"socks5"}else{kind},"name":name,"server":host,"port":port,"udp":true});
 match kind{
  "shadowsocks"=>{
   let auth=if pass.is_empty(){decode64(&user)?}else{format!("{user}:{pass}")};
   let (method,p)=auth.split_once(':').context("SS 认证无效")?;
   b["method"]=json!(method);c["cipher"]=json!(method);b["password"]=json!(p);c["password"]=json!(p);
  }
  "socks"=>{for v in [&mut b,&mut c]{v["username"]=json!(user);v["password"]=json!(pass)}}
  "tuic"|"vless"=>{for v in [&mut b,&mut c]{v["uuid"]=json!(user);if kind=="tuic"{v["password"]=json!(pass)}else if !get("flow").is_empty(){v["flow"]=json!(get("flow"))}}}
  _=>{b["password"]=json!(user);c["password"]=json!(user)}
 }
 if matches!(get("security"),"tls"|"reality")||matches!(kind,"trojan"|"anytls"|"tuic"|"hysteria2"){
  ensure!(!q.contains_key("insecure")||!q.contains_key("allowInsecure"),"校验参数重复");
  let insecure=matches!(get("insecure"),"true"|"1")||matches!(get("allowInsecure"),"1"|"true");
  let sni=if get("sni").is_empty(){&host[..]}else{get("sni")};
  let mut tls=json!({"enabled":true,"server_name":sni,"insecure":insecure});
  c["skip-cert-verify"]=json!(insecure);
  if kind=="vless"{c["tls"]=json!(true);c["servername"]=json!(sni)}else{c["sni"]=json!(sni)}
  if !get("fp").is_empty(){tls["utls"]=json!({"enabled":true,"fingerprint":get("fp")});c["client-fingerprint"]=json!(get("fp"))}
  if !get("alpn").is_empty(){tls["alpn"]=json!(get("alpn").split(',').collect::<Vec<_>>());c["alpn"]=tls["alpn"].clone()}
  if get("security")=="reality"{
   ensure!(!get("pbk").is_empty(),"缺少公钥");
   if get("fp").is_empty(){tls["utls"]=json!({"enabled":true,"fingerprint":"chrome"});c["client-fingerprint"]=json!("chrome");}
   tls["reality"]=json!({"enabled":true,"public_key":get("pbk"),"short_id":get("sid")});
   c["reality-opts"]=json!({"public-key":get("pbk"),"short-id":get("sid")});
  }
  b["tls"]=tls;
 }
 match get("type"){
  ""|"tcp"=>(),
  "grpc"=>{b["transport"]=json!({"type":"grpc","service_name":get("serviceName")});c["network"]=json!("grpc");c["grpc-opts"]=json!({"grpc-service-name":get("serviceName")});}
  t @ ("ws"|"xhttp")=>{
   let mut opt=json!({"path":get("path")});
   if !get("host").is_empty(){if t=="ws"{opt["headers"]=json!({"Host":get("host")})}else{opt["host"]=json!(get("host"))}}
   if t=="xhttp"&&!get("mode").is_empty(){opt["mode"]=json!(get("mode"))}
   c["network"]=json!(t);c[format!("{t}-opts")]=opt.clone();opt["type"]=json!(t);b["transport"]=opt;
  }
  _=>bail!("传输方式不支持")
 }
 Ok(Node{line:line.into(),name,sing:b,clash:c,tags:String::new()})
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn yaml_roundtrip(){let n=convert(&parse("proxies:\n - {name: HK, type: trojan, server: example.org, port: 443, password: abc, sni: example.org}").unwrap()[0]).unwrap();assert_eq!(n.sing["password"],"abc");assert_eq!(n.name,"HK")}
 #[test]fn json_roundtrip(){let n=convert(&parse(r#"{"outbounds":[{"type":"vless","server":"example.org","server_port":443,"uuid":"u","tls":{"enabled":true,"server_name":"cdn.example.org"}}]}"#).unwrap()[0]).unwrap();assert_eq!(n.clash["servername"],"cdn.example.org");}
}
