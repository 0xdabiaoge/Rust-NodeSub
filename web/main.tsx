import {Maintenance} from './maintenance'
import {QRCodeSVG} from 'qrcode.react'
import {Ops} from './operations'
import React,{useEffect,useState,useRef} from 'react'
import {createRoot} from 'react-dom/client'
const pages=['总览','服务器','入站与路由','节点凭据','成员与订阅','出站资源','外部节点','证书','订阅与批量分配','流量与通知','版本与备份','主控维护']
const pairs=(o:any)=>Object.entries<any>(o||{})
const bytes=(n:number)=>n<1024?n+' B':n<1048576?(n/1024).toFixed(1)+' KiB':n<1073741824?(n/1048576).toFixed(2)+' MiB':(n/1073741824).toFixed(2)+' GiB'
const coreName=(c:any)=>({'biao-box':'Biao-Box','sing-box':'sing-box','xray':'Xray'}[c||'biao-box']||c||'Biao-Box')
const protoName=(p:string)=>p==='forward'?'端口转发':p
const exitKind=(k:string)=>({socks:'SOCKS',http:'HTTP',https:'HTTPS',pool:'出口池',chain:'链式中转',node:'节点链接'}[k]||k)
const msg=(e:any)=>String(e).replace(/^Error:\s*/,'')
const pathTransports=['ws','http','httpupgrade','xhttp','grpc','h2']
function pageFromHash(){const n=Number((location.hash||'').replace('#',''));return Number.isInteger(n)&&n>=0&&n<pages.length?n:0}
function Field({n,t,d='',type='text',required=false}:any){return <label>{t}<input name={n} type={type} required={required} defaultValue={d} min={type==='number'?0:undefined} autoComplete="off"/></label>}
function Select({n,t,items,d,blank}:any){return <label>{t}<select name={n} defaultValue={d} required={!blank}>{blank&&<option value="">{blank}</option>}{(Array.isArray(items)?items.map(x=>[x,{name:x}]):pairs(items)).map(([k,x])=><option key={k} value={k}>{x.name}</option>)}</select></label>}
function ListenerFields({machines,token,exits,x}:any){
 const first=Object.keys(machines||{})[0]||''
 const [server,setServer]=useState(x.server||first)
 const [matrix,setMatrix]=useState<any[]>([])
 const [matrixError,setMatrixError]=useState('')
 const [kind,setKind]=useState(x.kind||'shadowsocks')
 const [transport,setTransport]=useState(x.transport||'')
 const [tls,setTls]=useState(x.tls||'')
 const core=(machines[server]?.core)||'biao-box'
 useEffect(()=>{
  let cancelled=false
  setMatrixError('')
  fetch('/api/matrix/'+encodeURIComponent(core),{headers:{Authorization:'Bearer '+token}}).then(async r=>{
   if(!r.ok)throw Error(await r.text())
   return r.json()
  }).then(j=>{if(!cancelled){
   const rows=j.protocols||[]
   setMatrix(rows)
   const protocols=rows.map((c:any)=>c.protocol)
   const next=protocols.includes(kind)?kind:(protocols[0]||'shadowsocks')
   setKind(next)
  }}).catch(e=>{if(!cancelled){setMatrix([]);setMatrixError(msg(e)||'无法读取该核心支持的协议')}})
  return ()=>{cancelled=true}
 },[server,token])
 useEffect(()=>{
  const row=matrix.find((c:any)=>c.protocol===kind)
  if(!row)return
  const trs=row.transports||['']
  const secs=row.securities||['']
  if(!trs.includes(transport))setTransport(trs[0]||'')
  if(!secs.includes(tls))setTls(secs[0]||'')
 },[matrix,kind])
 const row=matrix.find((c:any)=>c.protocol===kind)||{transports:[''],securities:['']}
 const protocols=matrix.map((c:any)=>c.protocol)
 const realityTrs:string[]|undefined=row.reality_transports
 const transportItems=(row.transports||[]).filter((t:string)=>{
  if(t==='') return false
  if(tls==='reality' && Array.isArray(realityTrs)) return realityTrs.includes(t)
  return true
 })
 const securityItems=(row.securities||[]).filter((s:string)=>{
  if(s==='') return false
  if(s==='reality' && Array.isArray(realityTrs) && !realityTrs.includes(transport)) return false
  return true
 })
 useEffect(()=>{
  if(!(tls==='reality' && Array.isArray(realityTrs))) return
  if(!realityTrs.includes(transport)){
   setTransport(realityTrs.includes('') ? '' : (realityTrs[0] || ''))
  }
 },[matrix,kind,transport,tls])
 const isForward=kind==='forward'
 const needsTls=tls==='tls'||tls==='reality'
 const needsPath=pathTransports.includes(transport)
 const transportChoices=((tls==='reality'&&Array.isArray(realityTrs))?realityTrs:(row.transports||['']))
 const showTransport=!isForward && (transportChoices.filter((t:string)=>t!=='').length>0)
 const showSecurity=!isForward && ((row.securities||['']).some((s:string)=>s!==''))
 return <>
  <label>服务器<select name="server" value={server} onChange={e=>setServer(e.target.value)} required>{pairs(machines).map(([k,m])=><option key={k} value={k}>{m.name} · {coreName(m.core)}</option>)}</select></label>
  <p className="hint">当前核心 {coreName(core)}{matrix.length?'，可选 '+protocols.length+' 种协议':''}。这里只列出这台服务器核心支持的协议。</p>
  {matrixError&&<p className="error">{matrixError}</p>}
  <div className="grid">
   <label>协议<select name="kind" value={kind} onChange={e=>setKind(e.target.value)} required>{protocols.map((p:string)=><option key={p} value={p}>{protoName(p)}</option>)}</select></label>
   {showTransport?<label>传输<select name="transport" value={transport} onChange={e=>setTransport(e.target.value)}>{transportChoices.includes('')&&<option value="">tcp/默认</option>}{transportItems.map((t:string)=><option key={t} value={t}>{t}</option>)}</select></label>:<input type="hidden" name="transport" value={isForward?'':transport}/>}
   {showSecurity?<label>安全<select name="tls" value={tls} onChange={e=>setTls(e.target.value)}>{(row.securities||['']).includes('')&&<option value="">无</option>}{securityItems.map((s:string)=><option key={s} value={s}>{s==='reality'?'Reality':s==='tls'?'TLS':s}</option>)}</select></label>:<input type="hidden" name="tls" value={isForward?'':tls}/>}
  </div>
  <div className="grid"><Field n="listen" t="监听地址" d={x.listen||"0.0.0.0"}/><Field n="port" t="端口（0 随机）" d={x.port??0} type="number"/></div>
  <div className="grid"><Field n="host" t="发布地址（默认跟随服务器）" d={x.host||''}/><Field n="public_port" t="映射端口（0 按映射池或同监听）" type="number" d={x.public_port||0}/></div>
  {isForward?<>
   <p className="hint">端口转发把进入本机监听端口的连接转到目标地址，不生成成员凭据，也不会写入订阅。</p>
   <div className="grid"><Field n="forward_host" t="转发目标地址" d={x.forward_host||''} required/><Field n="forward_port" t="转发目标端口" type="number" d={x.forward_port||''} required/><Select n="network" t="转发网络" items={['tcp','udp']} blank="tcp+udp" d={x.network||''}/></div>
   <input type="hidden" name="path" value={x.path||"/"}/>
  </>:<>
   {needsTls&&<Field n="sni" t={tls==='reality'?'Reality 握手域名':'SNI'} d={x.sni||''}/>}
   {tls==='tls'&&<Field n="cert" t="TLS 证书别名（被控机 certs 下的 .crt 和 .key）" d={x.cert||''}/>}
   {needsPath?<Field n="path" t={transport==='grpc'?'gRPC service name':'WS / XHTTP / HTTP 路径'} d={x.path||"/"}/>:<input type="hidden" name="path" value={x.path||"/"}/>}
   {tls==='reality'&&<details open><summary>Reality 密钥</summary><p className="hint">留空时由面板生成。私钥只在创建时填写。</p><Field n="private_key" t="私钥" type="password"/><Field n="public_key" t="公钥" d={x.public_key||''}/><Field n="sid" t="Short ID" d={x.sid||''}/></details>}
   <Select n="exit" t="出站" items={exits} blank="本机直连" d={x.exit||''}/>
  </>}
 </>
}

function Table({columns,rows}:any){
 const [search,S]=useState(''),[offset,O]=useState(0),[sort,Z]=useState([0,1])
 const headings=columns.split('|')
 const list=rows.filter(r=>r.slice(1).some(x=>typeof x==='string'&&x.toLowerCase().includes(search.toLowerCase()))||!search)
 if(sort[0])list.sort((a,b)=>sort[1]*String(a[sort[0]]).localeCompare(String(b[sort[0]]),'zh-Hans',{numeric:true}))
 const start=Math.min(offset,Math.max(0,Math.floor((list.length-1)/50)*50))
 return <><p className="scroll-hint muted">左右滑动表格可以查看其余列和操作。</p><div className="line"><input style={{width:260}} placeholder="筛选名称、地址或协议" aria-label="筛选" value={search} onChange={e=>{S(e.target.value);O(0)}}/><small>{list.length} 条记录</small></div>
 {list.length?<table><thead><tr>{headings.map((s,i)=><th key={s} className={s==='操作'?'actions':''} onClick={()=>{if(s!=='操作')Z([i+1,sort[0]===i+1?-sort[1]:1])}}>{s}{s!=='操作'&&sort[0]===i+1?(sort[1]===1?' ↑':' ↓'):''}</th>)}</tr></thead><tbody>{list.slice(start,start+50).map(([id,...r])=><tr key={id}>{r.map((item,i)=><td key={i} data-label={headings[i]} className={headings[i]==='操作'?'actions':''}>{item}</td>)}</tr>)}</tbody></table>:<div className="empty">{rows.length?'没有符合筛选条件的记录':'暂无记录'}</div>}
 {list.length>50&&<div className="line"><button disabled={start===0} onClick={()=>O(start-50)}>上一页</button>{start/50+1} / {Math.ceil(list.length/50)}<button disabled={start+50>=list.length} onClick={()=>O(start+50)}>下一页</button></div>}</>
}
function Modal({children,close,title,wide}:any){
 const ref=useRef<HTMLDialogElement>(null)
 useEffect(()=>{ref.current?.showModal()},[])
 return <dialog ref={ref} className={wide?'wide':''} onCancel={close}><div className="line dialog-head"><h2>{title}</h2><button type="button" onClick={close}>关闭</button></div><div className="dialog-body">{children}</div></dialog>
}
function App(){
 const [token,T]=useState(()=>{try{return sessionStorage.getItem('nodesub-session')||''}catch{return ''}}),[data,D]=useState<any>(),[page,setPage]=useState(pageFromHash),[modal,M]=useState<any>(),[error,E]=useState(''),[notice,N]=useState(''),[busy,B]=useState(false),[showKey,setShowKey]=useState(false),[listenerProto,setListenerProto]=useState(''),[listenerServer,setListenerServer]=useState('')
 const P=(i:number)=>{setPage(i);history.replaceState(null,'','#'+i);N('')}
 const seq=useRef(0)
 async function request(key:string,body?:any){
  const res=await fetch(body?'/api/action':'/api/state',{method:body?'POST':'GET',headers:{Authorization:'Bearer '+key,'Content-Type':'application/json'},body:body?JSON.stringify(body):undefined})
  if(!res.ok)throw Error(res.status===401?'管理令牌无效':await res.text()||'请求失败')
  return res.json()
 }
 async function refresh(key=token){
  const n=++seq.current
  try{const x=await request(key);if(n===seq.current){D(x);T(key);try{sessionStorage.setItem('nodesub-session',key)}catch{}}}catch(e){if(n===seq.current){E(msg(e));if(String(e).includes('管理令牌无效')){try{sessionStorage.removeItem('nodesub-session')}catch{};T('')}}}
 }
 useEffect(()=>{if(!token)return;const interval=setInterval(()=>refresh(token),15000);return()=>clearInterval(interval)},[token])
 useEffect(()=>{if(token&&!data)refresh(token)},[])
 useEffect(()=>{const onHash=()=>setPage(pageFromHash());addEventListener('hashchange',onHash);return ()=>removeEventListener('hashchange',onHash)},[])
 if(!data&&token&&!error)return <section className="login"><strong>NodeSub</strong><p className="muted">正在恢复登录…</p></section>
 if(!data)return <section className="login"><strong>NodeSub</strong><p className="muted">自托管节点控制台</p><form onSubmit={e=>{e.preventDefault();E('');refresh(String(new FormData(e.currentTarget).get('key')))}}><label>管理令牌<span className="password-row"><input name="key" type={showKey?'text':'password'} required autoComplete="off" aria-label="管理令牌"/></span></label><button type="button" className="linkish" onClick={()=>setShowKey(v=>!v)}>{showKey?'隐藏令牌':'显示令牌'}</button>{error&&<p className="error">{error}</p>}<button className="primary">进入控制台</button><p className="hint">登录会保留在当前浏览器标签页，关闭标签页后需要重新输入。</p></form></section>
 const {machines,grants,listeners,members,sources,exits}=data
 const online=x=>Date.now()/1000-x.seen<60
 const open=(op,title,id='',x:any={})=>{E('');M({op,title,id,x})}
 async function reveal(kind,id,title,suffix=''){
  try{
   const r=await fetch('/api/reveal/'+kind+'/'+id,{method:'POST',headers:{Authorization:'Bearer '+token}})
   if(!r.ok)throw Error(await r.text()||'暂不能获取链接')
   show(title,(await r.json()).value+suffix)
  }catch(e){E(msg(e))}
 }
 const show=(title,value)=>open('show',title,'',{value})
 const close=()=>{M(null);E('')}
 const {op,title,id,x}=modal||{}
 async function submit(e){
  e.preventDefault();const form=new FormData(e.currentTarget)
  let v:any=Object.fromEntries(form);const member=v.member
  for(const k of ['stats','port','public_port','gib','seconds','probe_interval','forward_port'])if(k in v)v[k]=+v[k]
  if(op==='limit')v={...v,expires:v.expires?Math.floor(Date.parse(v.expires)/1000):0,monthly:form.has('monthly'),disabled:form.has('disabled')}
  if(op==='external')v=form.getAll('sources')
  if(op==='route')v=v.exit
  B(true);E('')
  try{
   const result=await request(token,{op,id:id||v.listener,member,data:v})
   close()
   N('已保存')
   if(op==='cert')show('引用此证书别名',result.alias)
   if(op==='ticket'){
    const u=data.origin
    show('安装命令 · 30 分钟内仅可使用一次',"(set -eu; f=$(mktemp); trap 'rm -f \"$f\"' EXIT; curl -fsS '"+u+"/install' -o \"$f\" && printf '%s\\n' '"+result.ticket+"' | sh \"$f\" '"+u+"' '"+id+"')")
   }
   await refresh()
  }catch(e){E(msg(e))}finally{B(false)}
 }
 const limit=(key,item)=><><button onClick={()=>open('limit','用量与状态',key,item.limit)}>额度与停用</button><button onClick={()=>open('reset','重置当前周期用量',key)}>清零</button></>
 const quota=(n,l)=>bytes(n)+' / '+(l.gib?l.gib+' GiB':'不限')+(l.disabled?' · 已停用':l.expires&&l.expires<Date.now()/1000?' · 已到期':'')
 const add:any={1:['machine','添加服务器'],2:['listener','创建入站'],3:['grant','分配节点'],4:['member','创建成员'],5:['exit','添加出口'],6:['source','导入链接'],7:['cert','导入 PEM 证书']}
 const servers=<Table columns="名称|发布地址|Agent|核心|计量|回执|操作" rows={pairs(machines).map(([k,a])=>[k,a.name,a.host,<span className={online(a)?'ok':'muted'}>{a.blocked?'已撤销':online(a)?'在线 · '+a.arch:'离线'}<br/><small title={a.agent_hash}>{a.agent_hash?.slice(0,12)||'旧版需引导'} {a.agent_target&&a.agent_target!==a.agent_hash?'→ '+a.agent_target.slice(0,12):''} {a.agent_status}</small></span>,<span>{coreName(a.core)} · {a.release||'—'}<br/><small>{a.version||'—'}</small></span>,a.metering?'采集中':a.stats?'未采集':'关闭',a.synced?a.status:(a.status?.startsWith("配置失败")?a.status:"待应用"),<><button onClick={()=>open('ticket','生成一次性安装命令',k)}>安装</button><button onClick={()=>open('setCore','切换代理核心',k,a)}>切换核心</button><button onClick={()=>open('machineSettings','端口与计量',k,a)}>端口设置</button><button onClick={()=>open('retry','重新下发配置',k)}>重试</button><button onClick={()=>open('rename','重命名',k,a)}>改名</button>{a.blocked&&<button onClick={()=>open('deleteServer','删除服务器记录',k)}>移除</button>}<button onClick={()=>open('revoke','撤销绑定，远端已有服务仍将运行',k)}>撤销</button></>])}/>
 return <><aside><strong><i>◈</i>NodeSub</strong>
 <label className="nav-jump">页面<select aria-label="页面" value={page} onChange={e=>P(Number(e.target.value))}>{pages.map((s,i)=><option key={i} value={i}>{s}</option>)}</select></label>
 <nav>{pages.map((s,i)=><span key={i} className="nav-item">{[0,1,4,7].includes(i)&&<small className="nav-group">{({0:'概览',1:'节点',4:'订阅',7:'系统'})[i]}</small>}<button className={page===i?'chosen':''} onClick={()=>P(i)}>{s}</button></span>)}</nav>
 <div className="nav-tools"><button onClick={()=>{document.body.classList.toggle('dark');localStorage.setItem('theme',document.body.classList.contains('dark')?'dark':'light')}}>明暗切换</button><button onClick={()=>{try{sessionStorage.removeItem('nodesub-session')}catch{};location.hash='';location.reload()}}>退出</button></div></aside>
 <main><div className="line"><div><small>控制台 / {pages[page]}</small><h1>{pages[page]}</h1></div><div><button onClick={()=>refresh()}>刷新</button> {add[page]&&<button className="primary" onClick={()=>open(add[page][0],add[page][1])}>＋ {add[page][1]}</button>}</div></div>
 {error&&!modal&&<p className={/^(已保存|已更新|已复制)/.test(error)?"notice":"error"}>{error.replace(/^Error:\s*/,'')}</p>}
 {notice&&!modal&&<p className="notice" role="status">{notice}</p>}
 {page===0&&<><div className="grid">{[['在线服务器',pairs(machines).filter(([,x])=>online(x)).length+' / '+pairs(machines).length],['已配置入站',pairs(listeners).length],['分享成员',pairs(members).length],['已采集上下行总量',bytes(pairs(grants).reduce((n,[,x])=>n+x.up+x.down,0))]].map(([s,n])=><div className="card" key={s}><small>{s}</small><b>{n}</b></div>)}</div>
 <section><h2>运行概况</h2>
 <div className="statline">
  <button type="button" onClick={()=>P(2)}>入站 {pairs(listeners).filter(([,l])=>l.kind!=='forward').length}</button>
  <button type="button" onClick={()=>{setListenerProto('forward');P(2)}}>端口转发 {pairs(listeners).filter(([,l])=>l.kind==='forward').length}</button>
  <button type="button" onClick={()=>P(5)}>链式中转 {pairs(exits).filter(([,x])=>x.kind==='chain').length}</button>
  <button type="button" onClick={()=>P(5)}>出口池 {pairs(exits).filter(([,x])=>x.kind==='pool').length}</button>
 </div>
 {(()=>{const bad=pairs(machines).filter(([,a])=>a.blocked||!online(a)||(!a.synced&&!String(a.status||'').startsWith('配置失败'))||String(a.status||'').startsWith('配置失败'));return bad.length?<ul className="attention">{bad.map(([k,a])=><li key={k}><b>{a.name}</b> · {a.blocked?'已撤销':!online(a)?'离线':String(a.status||'').startsWith('配置失败')?a.status:'待应用'} <button type="button" onClick={()=>P(1)}>查看服务器</button></li>)}</ul>:<p className="ok">服务器当前没有离线、待应用或配置失败。</p>})()}
 </section>
 <section><h2>首次配置</h2><p>先添加服务器并安装 Agent，再创建成员和入站。每个入站自动为所选成员建立独立凭据。确认服务器已应用后，再复制成员订阅。</p><div className="statline"><button onClick={()=>P(1)}>管理服务器 →</button><button onClick={()=>P(2)}>入站与路由 →</button><button onClick={()=>P(4)}>成员与订阅 →</button></div></section></>}
 {page<=1&&<section><h2>服务器状态</h2><p className="muted">每 15 秒刷新。统计关闭或未采集时，用量与流量限额不可靠。撤销绑定不会停止远端核心。</p>{servers}</section>}
 {page===2&&<section>
 <div className="filters">
  <label>服务器<select value={listenerServer} onChange={e=>setListenerServer(e.target.value)}><option value="">全部服务器</option>{pairs(machines).map(([k,m])=><option key={k} value={k}>{m.name}</option>)}</select></label>
  <label>协议<select value={listenerProto} onChange={e=>setListenerProto(e.target.value)}><option value="">全部协议</option>{Array.from(new Set(pairs(listeners).map(([,l])=>l.kind))).sort().map(k=><option key={k} value={k}>{protoName(k)}</option>)}</select></label>
  {(listenerProto||listenerServer)&&<button type="button" onClick={()=>{setListenerProto('');setListenerServer('')}}>清除筛选</button>}
 </div>
 <Table columns="入站|服务器|协议|监听|发布|出口|操作" rows={pairs(listeners).filter(([,l])=>(!listenerServer||l.server===listenerServer)&&(!listenerProto||l.kind===listenerProto)).map(([k,l])=>[k,l.name,machines[l.server]?.name,l.kind==='forward'?<span>端口转发 · {l.network||'tcp+udp'}<br/><small>→ {l.forward_host||'未设置'}:{l.forward_port||'—'}</small></span>:[protoName(l.kind),l.transport,l.tls].filter(Boolean).join(' · '),l.listen+' / '+l.port,l.host+' / '+(l.public_port||l.port),l.kind==='forward'?'—':(exits[l.exit]?.name||'直连'),<><button onClick={()=>open('updateListener','编辑入站',k,l)}>编辑</button>{l.kind!=='forward'&&<button onClick={()=>open('route','修改出口',k,l)}>路由</button>}<button onClick={()=>open('port','更改端口',k,l)}>端口</button><button onClick={()=>open('undoListener','切回上次编辑前的入站',k)}>还原</button>{l.tls==='tls'&&l.kind!=='forward'&&<button onClick={()=>open('certRef','更换证书别名',k,l)}>证书</button>}{l.kind!=='forward'&&<button onClick={()=>open('grant','分配节点',k)}>添加用户</button>}<button className="danger" onClick={()=>open('remove',l.kind==='forward'?'删除端口转发（不可恢复）':'删除入站和关联凭据（不可恢复）',k)}>删除</button></>])}/>
 </section>}
 {page===3&&<section><Table columns="入站|成员|策略|上传累计|下载累计|周期用量|操作" rows={pairs(grants).map(([k,g])=>[k,listeners[g.listener].name,members[g.member].name,g.active?(g.confirmed?'已应用':'待应用'):'停用',bytes(g.up),bytes(g.down),quota(g.up+g.down-g.base,g.limit),<><button onClick={()=>reveal('grant',k,'节点链接')}>链接</button>{limit(k,g)}<button onClick={()=>open('renew','重置凭据，应用后旧链接失效',k)}>换密</button><button onClick={()=>open('deleteGrant','永久删除已停用凭据',k)}>删除</button></>])}/></section>}
 {page===4&&<section><p className="muted">换订阅地址不会撤销已导入的节点。外部节点不计入成员用量。</p><Table columns="成员|共享用量|凭据数|操作" rows={pairs(members).map(([k,m])=>[k,m.name,quota(m.used,m.limit),pairs(grants).filter(([,g])=>g.member===k).length,<><button onClick={()=>reveal('member',k,'Base64 订阅')}>订阅</button><button onClick={()=>reveal('member',k,'纯文本链接','?target=uri')}>URI</button>{['mihomo','biao-box','sing-box'].map(t=><button key={t} onClick={()=>reveal('member',k,t,'?target='+t)}>{t}</button>)}<button onClick={()=>open('external','混入外部节点',k,m)}>外部节点</button>{limit(k,m)}<button onClick={()=>open('rotate','替换订阅地址',k)}>换地址</button><button onClick={()=>open('rename','重命名',k,m)}>改名</button><button onClick={()=>open('deleteMember','删除无关联凭据的成员及其订阅',k)}>删除</button></>])}/></section>}
 {page===5&&<section><Table columns="出口|协议|地址|端口|操作" rows={pairs(exits).map(([k,x])=>[k,x.name,exitKind(x.kind),(x.kind==='chain'||x.kind==='pool')?<span className="hops">{(x.choices||[]).map((id,i)=><span key={id}>{i>0&&<i>{x.kind==='chain'?' → ':'、'}</i>}{exits[id]?.name||'已删除的出口'}</span>)}{!(x.choices||[]).length&&'—'}</span>:(x.host||'—'),(x.kind==='chain'||x.kind==='pool')?'—':x.port,<button className="danger" onClick={()=>open('remove','删除出口',k)}>删除</button>])}/></section>}
 {page===6&&<section><p>将导入的链接分配给成员后，链接会原样加入 URI 和 Base64 订阅。</p><Table columns="名称|条数|状态|同步|关联成员数|操作" rows={pairs(sources).map(([k,x])=>[k,x.name,x.count,x.status,x.remote?<><button onClick={()=>open('sync','立即同步',k)}>同步</button><button onClick={()=>open('schedule','定时同步',k,x)}>周期</button>{x.status.includes('待确认')&&<button onClick={()=>open('accept','接受节点骤减的版本',k)}>接受</button>}<button onClick={()=>open('restore','恢复上个版本',k)}>恢复</button></>:'手动',pairs(members).filter(([,m])=>m.external.includes(k)).length,<><button onClick={()=>open('editSource','替换来源或手动内容',k,x)}>编辑</button><button onClick={()=>open('remove','删除来源',k)}>删除</button></>])}/></section>}
 {page===7&&<section><p>导入的证书以独立别名保存。创建入站时填写对应别名，Agent 应用后上报有效期。也可引用被控机已有证书。</p><Table columns="服务器|别名|有效期" rows={pairs(machines).flatMap(([k,a])=>Array.from(new Set([...Object.keys(a.certificates),...pairs(data.certificates).filter(([,s])=>s===k).map(([alias])=>alias)])).map(alias=>[k+alias,a.name,<button onClick={()=>show('证书别名',alias)}>{alias.slice(0,20)}</button>,a.certificates[alias]||'等待引用']))}/></section>}
 {page===11&&<Maintenance token={token} data={data}/>}
 <Ops key={page} {...{page,data,token,refresh,show,open,E,reveal}}/>
 {modal&&<Modal title={title} close={close} wide={op==='listener'||op==='updateListener'}>{op==='show'?<>{typeof x.value==='string'&&new TextEncoder().encode(x.value).length<2000&&/^[a-z0-9-]+:\/\//i.test(x.value)&&<QRCodeSVG size={200} marginSize={4} value={x.value} level="L"/>}<textarea readOnly value={x.value} onFocus={e=>e.target.select()}/><button onClick={()=>navigator.clipboard.writeText(x.value).then(()=>N('已复制')).catch(()=>N('请手动复制'))}>复制</button></>:<form onSubmit={submit}>
 {op==='cert'&&<><Select n="server" t="服务器" items={machines}/><label>证书链 PEM<textarea name="pem" required/></label><label>未加密私钥 PEM<textarea name="private" required/></label></>}
 {op==='rename'&&<Field n="name" t="名称" d={x.name} required/>}
 {op==='schedule'&&<Field n="seconds" type="number" t="同步间隔（秒）" d={x.interval||21600} required/>}
 {op==='updateListener'&&<><p className="hint">{machines[x.server]?.name||'服务器'} · {x.kind==='forward'?'端口转发':[protoName(x.kind),x.transport,x.tls].filter(Boolean).join(' · ')} · 监听 {x.listen} / {x.port}。协议和服务器不能在这里更改。</p>{(x.kind==='forward'?['name','host','listen']:['name','host','listen',...((x.tls==='tls'||x.tls==='reality')?['sni']:[]),...(x.tls==='tls'?['cert']:[]),...(pathTransports.includes(x.transport)?['path']:[]),...(x.tls==='reality'?['sid','public_key']:[])]).map((n)=><Field key={n} n={n} t={{name:'名称',host:'发布地址',listen:'监听 IP',sni:x.tls==='reality'?'Reality 握手域名':'SNI',cert:'证书别名',path:x.transport==='grpc'?'gRPC service name':'路径',sid:'Short ID',public_key:'Reality 公钥'}[n]} d={x[n]}/>)}{x.kind==='forward'?<div className="grid"><Field n="forward_host" t="转发目标地址" d={x.forward_host||''} required/><Field n="forward_port" t="转发目标端口" type="number" d={x.forward_port||''} required/><Select n="network" t="转发网络" items={['tcp','udp']} blank="tcp+udp" d={x.network||''}/></div>:x.tls==='reality'?<Field n="private_key" t="Reality 私钥（留空保留）" type="password"/>:null}</>}
 {op==='machineSettings'&&<><Field n="pool" t="端口池" d={x.pool}/><Field n="mappings" t="新入站映射（内部=外部，逗号分隔）" d={x.mappings}/><Field n="stats" t="统计端口，0 表示关闭" type="number" d={x.stats}/><Field n="probe_interval" type="number" t="真实代理检查间隔（秒，0 关闭，最少 900）" d={x.probe_interval||0}/><small>启用后通过每个本地入站的首个活动凭据访问 Cloudflare 204，会产生少量用户流量，目标站点可见出口 IP。</small><label><input name="pause_shared" type="checkbox" defaultChecked={x.pause_shared}/> 断联超过 90 秒暂停共享限额凭据，计量故障时一并暂停独立限额凭据</label></>}
 {op==='certRef'&&<Field n="cert" t="证书别名" d={x.cert} required/>}
 {op==='port'&&<><Field n="port" t="监听端口（0 随机）" type="number" d={x.port}/><Field n="public_port" t="对外端口（0 按映射池或同监听）" type="number" d={x.public_port}/></>}
 {['machine','member','listener','source','exit'].includes(op)&&<Field n="name" t="名称" required/>}
 {op==='machine'&&<><Field n="host" t="默认发布 IP 或域名（IPv6 无方括号）" required/><Field n="pool" t="端口池" d="20000-39999" required/><Field n="mappings" t="可选 NAT 映射，如 20000-20009=30000-30009"/><Field n="stats" t="本机统计端口（0 关闭；Xray 请填 0）" type="number" d="0"/><label>代理核心<select name="core" defaultValue="biao-box"><option value="biao-box">Biao-Box</option><option value="sing-box">sing-box</option><option value="xray">Xray</option></select></label><Field n="release" t="核心版本" d="v1.0.1"/></>}
 {op==='listener'&&<ListenerFields machines={machines} token={token} exits={exits} x={x}/>}
 {op==='route'&&<Select n="exit" t="出站" items={exits} blank="本机直连" d={x.exit}/>}
 {op==='setCore'&&<><label>代理核心<select name="core" defaultValue={x.core||'biao-box'}><option value="biao-box">Biao-Box</option><option value="sing-box">sing-box</option><option value="xray">Xray</option></select></label><Field n="release" t="核心版本（留空用默认稳定版）" d={x.release||''}/><small>切换后被控机会下载并切换对应核心；Xray 请将统计端口设为 0。</small></>}
 {op==='grant'&&!id&&<Select n="listener" t="入站" items={listeners}/>}
 {op==='grant'&&<Select n="member" t="分配给成员" items={members}/>}
 {op==='listener'&&<div className="member-assign"><Select n="member" t="分配给成员" items={members} blank="暂不分配"/></div>}
 {op==='editSource'&&<Field n="name" t="名称" d={x.name} required/>}
 {['source','editSource'].includes(op)&&<><Field n="url" type="password" t="远程 HTTPS 地址（域名须列入 SOURCE_HOSTS，每 6 小时更新）"/><label>或粘贴 URI 列表、Base64、Clash YAML、sing-box JSON<textarea name="text"/></label></>}
 {op==='external'&&pairs(sources).map(([key,s])=><label key={key}><input type="checkbox" name="sources" value={key} defaultChecked={x.external.includes(key)}/> {s.name}</label>)}
 {op==='exit'&&<><Select n="kind" t="协议" items={['socks','http','https']}/><Field n="host" t="地址" required/><Field n="port" t="端口" type="number" required/><Field n="username" t="用户名"/><Field n="password" t="密码" type="password"/></>}
 {op==='limit'&&<><Field n="gib" t="流量额度 GiB（0 不限）" type="number" d={x.gib}/><Field n="expires" t="到期时间（本地时间）" type="datetime-local" d={x.expires?new Date(x.expires*1000-new Date(x.expires*1000).getTimezoneOffset()*60000).toISOString().slice(0,16):''}/><label><input name="monthly" type="checkbox" defaultChecked={x.monthly}/> 每月 UTC 1 日重置</label><label><input name="disabled" type="checkbox" defaultChecked={x.disabled}/> 停用</label></>}
 {op==='ticket'&&<p>仅在本人管理的目标机器上使用。请先确认已准备对应架构的安装包，勿转发安装命令。</p>}
 <button className="primary" disabled={busy}>{busy?'正在保存':'确认'}</button></form>}
 {notice&&op==='show'&&<p className="notice" role="status">{notice}</p>}{error&&<p className="error">{error}</p>}</Modal>}</main></>
}
if((localStorage.getItem('theme')|| (matchMedia('(prefers-color-scheme:dark)').matches?'dark':'light'))==='dark')document.body.classList.add('dark')
createRoot(document.getElementById('root')!).render(<App/>)
