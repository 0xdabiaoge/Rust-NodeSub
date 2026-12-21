use super::*;
use crate::codec::Node;
use anyhow::Result;
use regex::{Regex,RegexBuilder};

#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default)]
pub struct Profile{
 pub name:String,pub include:String,pub exclude:String,pub replace:String,pub with:String,
 pub prefix:String,pub sort:bool,pub dedup:bool,pub tags:String,pub groups:String,pub rules:String,
 pub order:String,pub template:String,pub hide_failed:bool
}
fn pattern(s:&str)->Result<Regex>{
 ensure!(s.len()<=512,"正则表达式过长");
 Ok(RegexBuilder::new(s).size_limit(256*1024).build()?)
}
fn pairs(text:&str)->Result<Vec<(&str,Regex)>>{
 text.lines().map(str::trim).filter(|s|!s.is_empty()).map(|line|{
  let (name,expr)=line.split_once('=').context("需要 名称=正则表达式")?;
  ensure!(!name.trim().is_empty(),"名称不能为空");Ok((name.trim(),pattern(expr.trim())?))
 }).collect()
}
impl Profile{
 pub fn validate(&self)->Result<()>{
  ensure!(self.tags.lines().count()<=32&&self.groups.lines().count()<=32&&self.prefix.len()<=128&&self.with.len()<=128,"规则超出限制");
  pattern(&self.include)?;pattern(&self.exclude)?;pattern(&self.replace)?;
  pairs(&self.tags)?;pairs(&self.groups)?;
  self.steps()?;self.base()?;Ok(())
 }
 fn base(&self)->Result<Value>{
  let mut base=json!({});
  if !self.template.trim().is_empty(){
   let input:Value=serde_yaml::from_str(&self.template)?;
   for (k,v) in input.as_object().context("模板必须为对象")?{
    ensure!(matches!(k.as_str(),"mode"|"log-level"|"ipv6"|"unified-delay"|"tcp-concurrent"|"profile"|"find-process-mode"|"geodata-mode"|"rule-providers"),"模板选项不受支持：{k}");
    base[k]=v.clone();
   }
  }Ok(base)
 }
 fn steps(&self)->Result<Vec<&str>>{
  let stages=["tags","filter","dedup","rename","sort"];
  if self.order.trim().is_empty(){return Ok(stages.to_vec())}
  let list:Vec<_>=self.order.split(',').map(str::trim).collect();
  ensure!(list.len()==5&&stages.iter().all(|s|list.contains(s)),"处理顺序需包含全部五项且不重复");
  Ok(list)
 }
 pub fn process(&self,nodes:&mut Vec<Node>)->Result<Vec<Value>>{
  let tags=pairs(&self.tags)?;
  let keep=pattern(&self.include)?;let drop=pattern(&self.exclude)?;let rename=pattern(&self.replace)?;
  let mut trace=vec![];
  let label=|n:&Node|format!("{} {} {}",n.name,n.sing["type"].as_str().unwrap_or(""),n.tags);
  for step in self.steps()?{
   let before=nodes.len();
   match step{
    "tags"=>for n in nodes.iter_mut(){
     let text=label(n);
     for (tag,re) in &tags{if re.is_match(&text){n.tags.push(' ');n.tags.push_str(tag)}}
    }
    "filter"=>nodes.retain(|n|{let text=label(n);keep.is_match(&text)&&(self.exclude.is_empty()||!drop.is_match(&text))}),
    "dedup" if self.dedup=>{
     let mut seen=std::collections::HashSet::new();
     nodes.retain(|n|seen.insert(catalog::identify(&n.line)))
    }
    "rename" if !self.replace.is_empty()||!self.prefix.is_empty()=>for n in nodes.iter_mut(){
     ensure!(n.name.len()<=512,"节点名过长");
     let name=if self.replace.is_empty(){n.name.clone()}else{rename.replace_all(&n.name,self.with.as_str()).into_owned()};
     ensure!(name.len()<=512,"重命名结果过长");
     n.rename(&format!("{}{name}",self.prefix))
    }
    "sort" if self.sort=>nodes.sort_by(|a,b|a.name.cmp(&b.name)),
    _=>()
   }
   trace.push(json!({"step":step,"before":before,"after":nodes.len()}));
  }
  let mut names=std::collections::HashSet::new();
  let mut suffix=Map::<usize>::new();
  for n in nodes.iter_mut(){
   let mut name=if n.name.is_empty(){"Node".to_string()}else{n.name.clone()};
   let orig=name.clone();let seq=suffix.entry(orig.clone()).or_insert(1);
   while !names.insert(name.clone()){*seq+=1;name=format!("{orig} ({seq})")}
   if name!=n.name{n.rename(&name)}
  }
  Ok(trace)
 }
 pub fn mihomo(&self,nodes:&[Node])->Result<Value>{
  let mut cfg=self.base()?;
  let mut groups=vec![];
  let mut names:Vec<&str>=vec![];
  for (name,re) in pairs(&self.groups)?{
   ensure!(name!="NodeSub"&&!names.contains(&name),"分组名称冲突");
   let matched:Vec<_>=nodes.iter().filter(|n|re.is_match(&format!("{} {}",n.name,n.tags))).map(|n|&n.name).collect();
   if !matched.is_empty(){groups.push(json!({"type":"select","name":name,"proxies":matched}));names.push(name)}
  }
  for n in nodes{ensure!(n.name!="NodeSub"&&!names.contains(&n.name.as_str()),"节点与代理组重名");names.push(&n.name)}
  groups.insert(0,json!({"name":"NodeSub","type":"select","proxies":names}));
  let mut rules:Vec<_>=self.rules.lines().map(str::trim).filter(|s|!s.is_empty()).collect();
  if !rules.iter().any(|s|s.starts_with("MATCH,")){rules.push("MATCH,NodeSub")}
  for line in &rules{
   let mut fields=line.split(',').map(str::trim).collect::<Vec<_>>();
   if fields.last()==Some(&"no-resolve"){fields.pop();}
   let action=fields.last().copied().unwrap_or_default();
   ensure!(fields.len()>=2&&(matches!(action,"DIRECT"|"REJECT"|"REJECT-DROP"|"NodeSub")||names.contains(&action)),"分流规则引用不存在的策略");
   if fields[0]=="RULE-SET"{ensure!(cfg["rule-providers"].get(fields[1]).is_some(),"找不到规则集")}
  }
  cfg["proxies"]=json!(nodes.iter().map(|n|&n.clash).collect::<Vec<_>>());
  cfg["proxy-groups"]=json!(groups);cfg["rules"]=json!(rules);Ok(cfg)
 }
}
pub fn render(d:&Data,k:&str,m:&Member,target:&str,profile:&Profile)->Result<Response>{
 let mut nodes=vec![];
 for (uid,g) in &d.grants{
  if g.member!=k||!d.active(g){continue}
  let l=&d.listeners[&g.listener];let machine=&d.machines[&l.server];
  if machine.blocked||machine.applied.is_empty(){continue}
  if !d.confirmed(uid,g){continue}
  if profile.hide_failed&&machine.failures.get(&l.i.port.to_string()).copied().unwrap_or(0)>=3{continue}
  let line=uri(&l.i,&g.key);
  let mut sing=l.i.outbound(&Account{name:uid.clone(),key:g.key.clone()});sing["tag"]=json!(l.i.name);
  let mut clash=mihomo(&l.i,&g.key,uid);clash["name"]=json!(l.i.name);
  nodes.push(Node{line,name:l.i.name.clone(),sing,clash,tags:machine.name.clone()});
 }
 let mut selected=m.selected.iter().cloned().collect::<std::collections::HashSet<_>>();
 let mut external=Map::<usize>::new();
 for (source,src) in &d.sources{
  let all=m.external.contains(source);
  if !all&&selected.is_empty(){continue}
  for line in src["lines"].as_array().context("外部来源格式错误")?{
   let line=line.as_str().context("无效链接")?;
   let uid=catalog::identify(line);
   if !selected.remove(&uid)&&!all{continue}
   let source_name=src["name"].as_str().unwrap_or("");
   if let Some(i)=external.get(line){
    nodes[*i].tags.push(' ');nodes[*i].tags.push_str(source_name);continue
   }
   ensure!(nodes.len()<20000,"单次输出节点过多");
   let mut node=catalog::node(line);
   node.tags=source_name.to_string();
   if !d.override_node(&mut node){continue}
   external.insert(line.to_owned(),nodes.len());
   nodes.push(node);
  }
 }
 let before=nodes.len();let trace=profile.process(&mut nodes)?;
 if !matches!(target,"uri"|"base64"|"preview"){
  ensure!(nodes.iter().all(|n|n.sing["type"].is_string()),"含不支持的扩展参数，请改为 URI 或排除对应节点");
 }
 if target=="preview"{return Ok(Json(json!({"before":before,"after":nodes.len(),"trace":trace,"nodes":nodes.iter().take(500).map(|n|json!({"name":n.name,"tags":n.tags,"protocol":n.sing["type"]})).collect::<Vec<_>>()})).into_response())}
 if nodes.is_empty(){return Ok(StatusCode::SERVICE_UNAVAILABLE.into_response())}
 match target{
  "uri"|"base64"=>{let s=nodes.into_iter().map(|n|n.line).collect::<Vec<_>>().join("\n");Ok(if target=="uri"{s}else{STANDARD.encode(s)}.into_response())}
  "mihomo"=>Ok(Json(profile.mihomo(&nodes)?).into_response()),
  "biao-box"|"sing-box"=>{
   ensure!(target!="sing-box"||nodes.iter().all(|n|n.sing["transport"]["type"]!="xhttp"),"官方核心目标含 XHTTP");
   Ok(Json(json!({"outbounds":nodes.iter().map(|n|&n.sing).collect::<Vec<_>>()})).into_response())
  }
  _=>Ok(StatusCode::BAD_REQUEST.into_response())
 }
}
