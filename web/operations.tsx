import {Catalog,Stages} from './catalog'
import React,{useState} from 'react'
const exitKind=(k:string)=>({socks:'SOCKS',http:'HTTP',https:'HTTPS',node:'节点链接'}[k]||k)
const rows=(v:any)=>Object.entries<any>(v||{})
function ChainEditor({exits,onSave,busy}:{exits:any,onSave:(name:string,choices:string[])=>void,busy:boolean}){
 const available=rows(exits).filter(([,x]:any)=>x.kind!=='pool'&&x.kind!=='chain')
 const [order,setOrder]=useState<string[]>([])
 const [name,setName]=useState('')
 const unused=available.filter(([id]:any)=>!order.includes(id))
 return <div>
  <p>按添加顺序中转（可上移/下移/移除）。第 1 跳是入口之后最先经过的出口，最后一跳连到目标。客户端仍只看到入口节点。</p>
  <label>链路名称<input value={name} onChange={e=>setName(e.target.value)} required placeholder="链路名称"/></label>
  <div>{order.map((id,i)=><div className="line" key={id}><span><b>{i+1}</b> {exits[id]?.name||id} <small className="muted">{exitKind(exits[id]?.kind)}</small>{i===0?<small className="muted"> · 第一跳</small>:null}{i===order.length-1&&order.length>1?<small className="muted"> · 最后一跳</small>:null}</span><span>
   <button type="button" disabled={i===0} onClick={()=>setOrder(o=>{const n=[...o];[n[i-1],n[i]]=[n[i],n[i-1]];return n})}>上移</button>
   <button type="button" disabled={i===order.length-1} onClick={()=>setOrder(o=>{const n=[...o];[n[i+1],n[i]]=[n[i],n[i+1]];return n})}>下移</button>
   <button type="button" onClick={()=>setOrder(o=>o.filter(x=>x!==id))}>移除</button>
  </span></div>)}</div>
  <label>添加一跳<select defaultValue="" onChange={e=>{const v=e.target.value;if(v){setOrder(o=>[...o,v]);e.target.value=''}}}><option value="">选择出口…</option>{unused.map(([id,x]:any)=><option key={id} value={id}>{x.name}</option>)}</select></label>
  {order.length>0&&<p className="hint">顺序：入口 → {order.map(id=>exits[id]?.name||id).join(' → ')} → 目标</p>}
 {order.length===1&&<p className="hint">当前只有 1 跳。链式中转通常至少两跳，仍可保存单跳。</p>}
 <button className="primary" disabled={busy||!name.trim()||order.length<1} onClick={()=>onSave(name.trim(),order)}>{busy?'正在保存':'保存链路'}</button>
 </div>
}
const size=(n:number)=>(n/1048576).toFixed(2)+' MiB'
const when=(n:number)=>new Date(n*1000).toLocaleString()
function Options({items}:{items:any}){
 return <>{rows(items).map(([k,x])=><option key={k} value={k}>{x.name}</option>)}</>
}
export function Ops({page,data,token,refresh,show,open,E,reveal}:any){
 const {machines,ops,listeners,members}=data
 const [selected,setSelected]=useState('')
 const [preview,setPreview]=useState<any>()
 const [busy,setBusy]=useState(false)
 const [profile,setProfile]=useState('')
 const [saved,setSaved]=useState(false)
 const [batchFilter,setBatchFilter]=useState('')
 const [batchPicked,setBatchPicked]=useState<string[]>([])
 const p=ops.profiles[profile]||{}
 const auth={Authorization:'Bearer '+token}
 async function task(fn){
  if(busy)return
  setBusy(true);E('')
  try{await fn()}catch(e){E(String(e).replace(/^Error:\s*/,''))}finally{setBusy(false)}
 }
 async function act(op:string,id:string,v:any){
  const r=await fetch('/api/action',{method:'POST',headers:{...auth,'Content-Type':'application/json'},body:JSON.stringify({op,id,data:v})})
  if(!r.ok)throw Error(await r.text())
  const result=await r.json()
  await refresh()
  return result
 }
 function send(op:string,id=''){
  return (e:any)=>{
   e.preventDefault()
   let v:any
   if(e._chain){v={name:e._chain.name,choices:e._chain.choices}}
   else{
    const form=new FormData(e.currentTarget);v=Object.fromEntries(form)
    for(const key of ['listeners','servers','choices'])v[key]=form.getAll(key)
    for(const key of ['sort','dedup','rollback','hide_failed'])v[key]=form.has(key)
   }
   if(['upgrade','batch','rebind'].includes(op)&&!confirm('确认对选中服务器或入站执行操作？'))return
   task(async()=>{
    if(op==='rebind'){
     const r=await act('ticket',v.server,{})
     const u=data.origin
     show('重新绑定 · 在原被控机执行',"f=$(mktemp) && curl -fsS '"+u+"/rebind' -o \"$f\" && printf '%s\\n' '"+r.ticket+"' | sh \"$f\" '"+u+"' '"+v.server+"'; rm -f \"$f\"")
     return
    }
    const result=await act(op,id,v)
    if(op==='selfCert')show('证书别名与需手动信任的公钥证书',result.alias+'\n'+result.pem)
    else if(op==='profile')setProfile(result.id)
    else E('已保存，请检查应用回执')
   })
  }
 }
 const save=<button className="primary" disabled={busy}>确认保存</button>
 if(page===6)return <><Catalog {...{data,token,refresh,E}}/><section><h2>独立转换工具</h2><p>输入交由当前主控处理，不保存到节点库。</p>
 <form onSubmit={e=>{e.preventDefault();const body=Object.fromEntries(new FormData(e.currentTarget));task(async()=>{
  const r=await fetch('/api/convert',{method:'POST',headers:{...auth,'Content-Type':'application/json'},body:JSON.stringify(body)})
  if(!r.ok)throw Error('转换失败，请检查输入格式、协议和方案')
  const text=await r.text();show('转换结果',r.headers.get('content-type')?.includes('json')?JSON.stringify(JSON.parse(text),null,2):text)
 })}}>
 <textarea name="text" placeholder="粘贴 URI、Base64、Mihomo YAML 或 sing-box JSON" required/>
 <div className="grid"><label>方案<select name="profile"><option value="">默认</option><Options items={ops.profiles}/></select></label>
 <label>目标<select name="target">{['preview','uri','base64','mihomo','sing-box','biao-box'].map(t=><option key={t}>{t}</option>)}</select></label></div>
 <button disabled={busy}>转换</button></form></section></>
 if(page===8)return <>
 <section><h2>批量分配</h2><form onSubmit={send('batch')}>
 <label>成员<select name="member" required><Options items={members}/></select></label>
 <div className="filters"><label>筛选入站<input value={batchFilter} onChange={e=>setBatchFilter(e.target.value)} placeholder="名称、服务器或协议"/></label><span className="muted">已选 {batchPicked.length} 个</span></div>
 <div className="line"><button type="button" onClick={()=>{const ids=rows(listeners).filter(([,l])=>l.kind!=='forward'&&[machines[l.server]?.name,l.name,l.kind,l.transport,l.tls].join(' ').toLowerCase().includes(batchFilter.toLowerCase())).map(([k])=>k);setBatchPicked(p=>Array.from(new Set([...p,...ids])))}}>选中当前筛选</button><button type="button" onClick={()=>setBatchPicked([])}>清空选择</button></div>
 {batchPicked.map(id=><input key={id} type="hidden" name="listeners" value={id}/>)}<div className="pick-list">{rows(listeners).filter(([,l])=>l.kind!=='forward').filter(([,l])=>[machines[l.server]?.name,l.name,l.kind,l.transport,l.tls].join(' ').toLowerCase().includes(batchFilter.toLowerCase())).map(([k,l])=><label key={k}><input type="checkbox" checked={batchPicked.includes(k)} onChange={e=>setBatchPicked(p=>e.target.checked?[...p,k]:p.filter(x=>x!==k))}/> <span>{machines[l.server]?.name} · {l.name}</span><small>{[l.kind,l.transport,l.tls].filter(Boolean).join(' · ')}</small></label>)}</div>
 {rows(listeners).some(([,l])=>l.kind==='forward')&&<p className="hint">端口转发不分配成员，已从列表中排除。</p>}
 {!rows(listeners).some(([,l])=>l.kind!=='forward')&&<p className="empty">暂无可分配的入站</p>}
 {save}</form></section>
 <section><h2>处理方案</h2>
 <select value={profile} onChange={e=>setProfile(e.target.value)}><option value="">新建方案</option><Options items={ops.profiles}/></select>
 <form key={profile} onSubmit={send('profile',profile)}><Stages value={p.order}/>
 <div className="grid">{[['name','名称'],['include','保留匹配'],['exclude','排除匹配'],['replace','替换正则'],['with','替换为'],['prefix','统一前缀']].map(([key,title])=><label key={key}>{title}<input name={key} required={key==='name'} defaultValue={p[key]}/></label>)}</div>
 <div className="grid">{[['dedup','链接去重'],['sort','名称排序'],['hide_failed','隐藏连续 3 次监听异常的入站']].map(([key,title])=><label key={key}><input name={key} type="checkbox" defaultChecked={p[key]}/> {title}</label>)}</div>
 <div className="grid">{[['tags','自动标签','香港=(?i)香港|HK'],['groups','Mihomo 分组','亚洲=香港|日本'],['rules','分流规则','DOMAIN-SUFFIX,example.org,DIRECT'],['template','Mihomo 模板 YAML','mode: rule']].map(([key,title,example])=><label key={key}>{title}<textarea name={key} placeholder={example} defaultValue={p[key]}/></label>)}</div>
 <p>每行一条。标签和分组采用 名称=正则。过滤可匹配节点名、协议、来源与标签。引用的组必须存在。</p>{save}
 {profile&&<button type="button" onClick={()=>open('dropProfile','删除未引用的方案',profile)}>删除</button>}
 </form></section>
 <section><h2>创建额外订阅</h2><form onSubmit={send('share')}><div className="grid"><label>订阅名称<input name="name" required/></label><label>成员<select name="member" required><Options items={members}/></select></label><label>方案<select name="profile"><option value="">全部</option><Options items={ops.profiles}/></select></label></div>{save}</form>
 {rows(ops.shares).map(([id,s])=><div className="line" key={id}><b>{s.name} · {members[s.member]?.name}</b><div>
 <button onClick={()=>task(async()=>{const r=await fetch('/api/preview/'+id,{headers:auth});if(!r.ok)throw Error(await r.text());setPreview(await r.json())})}>预览</button>
 {['uri','base64','mihomo','sing-box','biao-box'].map(t=><button key={t} onClick={()=>reveal('share',id,t,'?target='+t)}>{t}</button>)}
 <button onClick={()=>open('dropShare','撤销此地址，已导出的凭据仍有效',id)}>撤销</button></div></div>)}
 {preview&&<><p>处理前 {preview.before} 条，处理后 {preview.after} 条。最多显示 500 条。</p>{preview.trace?.map(t=><small key={t.step}>{t.step} {t.before} → {t.after}　</small>)}{preview.nodes.map((n,i)=><div key={i}>{n.name} · {n.protocol} · {n.tags}</div>)}</>}
 </section></>
 if(page===9)return <>
 <section><h2>用量历史</h2><select value={selected} onChange={e=>setSelected(e.target.value)}><option value="">全部现有成员</option><Options items={members}/></select>
 <p className="muted">每日最后一次上报的累计总量，UTC 日期。首日没有前一日基线。</p>
 {(()=>{const days=Object.keys(ops.days).sort();const sum=(d:string)=>rows(ops.days[d]).filter(([k])=>selected?k===selected:members[k]).reduce((t,[,x])=>t+x,0);const change=days.map((d,i)=>i?Math.max(0,sum(d)-sum(days[i-1])):0);return days.map((day,i)=><div className="line" key={day}><span>{day}</span><meter value={change[i]} max={Math.max(1,...change)}/><span>{i?size(change[i]):'—'} · 累计 {size(sum(day))}</span></div>).reverse()})()}</section>
 <section><h2>本机监听检查</h2><p>Agent 读取本机监听状态。仅代表端口存在，不保证公网连通或认证成功。</p>
 {rows(machines).map(([id,a])=><div key={id}><b>{a.name}</b> · {a.seen?when(a.seen):'未注册'}<div className="checks">{rows(a.checks).length?rows(a.checks).map(([port,ok])=><span key={port} className={ok?'ok':'warn'}>{port} {ok?'监听中':'异常'} {a.probe_interval&&a.latency?.[port]!=null?(a.latency[port]<0?'代理检查失败':a.latency[port]+' ms')+' · '+when(a.probe_at):''}</span>):<span className="muted">暂无检查结果</span>}</div></div>)}</section>
 <section><details open={ops.alerts.length<=8}><summary>运行通知 · {ops.alerts.length} 条</summary>{!ops.alerts.length&&<p className="empty">暂无通知</p>}{ops.alerts.map((x,i)=><div key={i}>{when(x.at)}　{x.machine}　{x.message}</div>)}</details></section>
 <section><details><summary>操作记录 · {ops.log.length} 条</summary>{!ops.log.length&&<p className="empty">暂无操作记录</p>}{ops.log.map((x,i)=><div key={i}>{when(x.at)}　{x.action}　<small>{x.object}</small></div>)}</details></section></>
 if(page===10)return <>
 <section><h2>主控缓存发布包</h2><form onSubmit={e=>{e.preventDefault();const f=new FormData(e.currentTarget);task(async()=>{
 const tag=String(f.get('tag')),arch=String(f.get('arch'))
 const r=await fetch('/api/cache/'+encodeURIComponent(tag)+'/'+arch,{method:'POST',headers:auth})
 if(!r.ok)throw Error(await r.text())
 show('独立核对上游摘要后写入被控机 release-pins',(await r.json()).digest+'  biao-box-'+tag+'-'+arch+'.tar.gz')
 })}}><input name="tag" placeholder="正式版本 vX.Y.Z" required/><select name="arch"><option>amd64</option><option>arm64</option></select><button disabled={busy}>缓存并查看摘要</button></form></section>
 <section><h2>核心版本</h2><form onSubmit={send('upgrade')}><p>升级会重启目标机器的核心。请先选择一台。有本机摘要授权时使用主控缓存，否则按核心类型从对应 GitHub Release 下载并核对摘要（Biao-Box / sing-box / Xray）。</p>
 {rows(machines).map(([id,a])=><label key={id}><input type="checkbox" name="servers" value={id}/> {a.name} · 当前 {a.version||'未知'} · 目标 {a.release||'初始版本'} · {a.status}</label>)}
 <label>核心类型<select name="core"><option value="">保持不变</option><option value="biao-box">biao-box</option><option value="sing-box">sing-box</option><option value="xray">xray</option></select></label><label>版本号（留空恢复安装时的原始核心）<input name="tag" placeholder="v1.0.1 / v1.14.11 / v26.12.22"/></label><label><input type="checkbox" name="rollback"/> 切回上一次指定的版本</label>{save}</form></section>
 <section><h2>恢复绑定</h2><form onSubmit={send('rebind')}><label>选择已撤销绑定或从备份恢复的服务器<select name="server" required><Options items={machines}/></select></label><button disabled={busy}>生成重新绑定命令</button></form></section>
 <section><h2>加密备份与恢复</h2><p>备份包含主控配置、凭据和用量，不含被控机本地文件。恢复会覆盖当前主控数据并断开全部 Agent 的绑定。保留原 DATA_KEY。</p>
 <button onClick={()=>task(async()=>{const r=await fetch('/api/backup',{headers:auth});if(!r.ok)throw Error('备份失败');const a=document.createElement('a');a.href=URL.createObjectURL(await r.blob());a.download='nodesub-'+Date.now()+'.nsb';a.click();setTimeout(()=>URL.revokeObjectURL(a.href),5000);setSaved(true)})}>下载加密备份</button>
 <label>请先保存当前备份，然后选取待恢复文件<input type="file" accept=".nsb" disabled={!saved||busy} onChange={e=>{
  const file=e.target.files?.[0];if(!file)return;e.target.value=''
  task(async()=>{const post=(h:any)=>fetch('/api/restore',{method:'POST',headers:{...auth,...h},body:file});const r=await post({});if(!r.ok)throw Error('备份无效或密钥不匹配')
   const info=await r.json();if(!confirm('覆盖主控并恢复 '+info.servers+' 台服务器、'+info.members+' 位成员？需重新绑定 Agent。'))return
   if(!(await post({'x-confirm-restore':info.confirm})).ok)throw Error('恢复失败');location.reload()})
 }}/></label></section></>
 if(page===5)return <section><h2>从 URI 建立出口</h2><form onSubmit={send('exitNode')}><label>名称<input name="name" required/></label><label>单个节点链接<input type="password" name="uri" required/></label>{save}</form>
 <h2>自动选择出口池</h2><p>核心将通过候选出口定期访问延迟测试目标。仅选择获授权的出口。至少选择 2 个出口。</p><form onSubmit={send('pool')}><input name="name" required placeholder="集合名称"/>{rows(data.exits).filter(([,x])=>x.kind!=='pool'&&x.kind!=='chain').map(([id,x])=><label key={id}><input type="checkbox" name="choices" value={id}/> {x.name}</label>)}{save}</form>
 <h2>链式中转</h2><ChainEditor exits={data.exits} onSave={(name,choices)=>send('chain')({preventDefault(){},_chain:{name,choices}})} busy={busy}/></section>
 if(page===7)return <section><h2>生成自签名证书</h2><form onSubmit={send('selfCert')}><p>仅用于可手动导入信任的环境，客户端要单独信任证书。</p><select name="server" required><Options items={machines}/></select><input name="host" required placeholder="域名"/>{save}</form></section>
 return null
}
