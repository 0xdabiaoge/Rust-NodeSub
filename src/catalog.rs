use super::*;
use anyhow::Result;
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
pub struct Override{pub name:String,pub tags:String,pub hidden:bool}

pub fn identify(line:&str)->String{
 if let Ok(mut n)=codec::convert(line){
  n.sing.as_object_mut().unwrap().remove("tag");
  return hash(&n.sing.to_string())
 }
 hash(line.split('#').next().unwrap_or(""))
}
pub fn node(line:&str)->codec::Node{
 codec::convert(line).unwrap_or_else(|_|codec::Node{
  line:line.into(),name:line.split_once('#').map(|(_,n)|n.to_owned()).unwrap_or_else(||"External".into()),
  tags:String::new(),sing:json!({}),clash:json!({})
 })
}
impl Data{
 pub fn override_node(&self,n:&mut codec::Node)->bool{
  if self.overrides.is_empty(){return true}
  if let Some(o)=self.overrides.get(&identify(&n.line)){
   if o.hidden{return false}
   if !o.name.is_empty(){n.rename(&o.name)}
   n.tags.push(' ');n.tags.push_str(&o.tags)
  }
  true
 }
 pub fn catalog_edit(&mut self,op:&str,key:&str,v:&Value)->Result<()>{
  let keys:Vec<String>=serde_json::from_value(v["ids"].clone())?;
  ensure!(!keys.is_empty()&&keys.len()<=10000,"请选择节点");
  let known:std::collections::HashSet<_>=self.sources.values()
   .flat_map(|s|s["lines"].as_array().into_iter().flatten()).filter_map(Value::as_str).map(identify).collect();
  for uid in keys{
   ensure!(known.contains(&uid),"节点已变化，请刷新");
   match op{
    "override"=>{
     let x:Override=serde_json::from_value(v["settings"].clone())?;
     ensure!(x.name.len()<=256&&x.tags.len()<=256,"名称或标签过长");
     self.overrides.insert(uid,x);
    }
    "clearOverride"=>{self.overrides.remove(&uid);}
    "hide"|"unhide"=>self.overrides.entry(uid).or_default().hidden=op=="hide",
    "collect"=>{
     let m=self.members.get_mut(key).context("成员不存在")?;
     if !m.selected.contains(&uid){m.selected.push(uid);}
    }
    "uncollect"=>self.members.get_mut(key).context("成员不存在")?.selected.retain(|s|s!=&uid),
    _=>anyhow::bail!("无效操作")
   }
  }
  Ok(())
 }
}
pub async fn list(State(app):State<Shared>,h:HeaderMap)->Response{
 let data={
  let a=app.lock().unwrap();if !a.allowed(&h){return denied()}
  a.data.clone()
 };
 let mut inventory=Map::<Value>::new();
 for (source,s) in &data.sources{
  for line in s["lines"].as_array().into_iter().flatten().filter_map(Value::as_str){
   let key=identify(line);
   let item=inventory.entry(key.clone()).or_insert_with(||{
    let n=node(line);
    json!({"name":n.name,"host":n.sing["server"],"protocol":n.sing["type"],"sources":[],"override":data.overrides.get(&key)})
   });
   let ids=item["sources"].as_array_mut().unwrap();
   if !ids.iter().any(|v|v.as_str()==Some(source.as_str())){ids.push(json!(source))}
  }
 }
 Json(inventory).into_response()
}
