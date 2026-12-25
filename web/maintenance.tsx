import React,{useEffect,useState,useRef} from 'react'

const labels={check:'检查新版本',upgrade:'更新主控',local:'安装已导入镜像',restart:'重启主控',renew:'检查证书续期',sync:'同步镜像内 Agent',core:'准备核心安装包'}
const short=(x='')=>x.replace(/^sha256:/,'').slice(0,12)
export function Maintenance({token,data}:any){
 const [info,set]=useState<any>(),[error,err]=useState(''),[note,say]=useState('')
 const [version,V]=useState(''),[core,C]=useState(''),[arch,A]=useState('amd64'),[sending,S]=useState(false)
 const serial=useRef(0)
 async function query(op='',target=''){
  const r=await fetch('/api/maintenance',{method:op?'POST':'GET',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json','X-NodeSub-Operation':op||'status'},body:op?JSON.stringify({op,target,nonce:info.nonce}):undefined})
  const v=await r.json().catch(()=>({}))
  if(!r.ok)throw Error(v.error||'请求未完成，请检查权限和参数')
  return v
 }
 async function refresh(){
  const n=++serial.current
  try{const v=await query();if(n===serial.current){set(v);err('');if(!v.busy)say('')}}
  catch(e){if(n===serial.current)err(String(e).replace(/^Error:\s*/,''))}
 }
 useEffect(()=>{refresh();const t=setInterval(refresh,8000);return()=>{clearInterval(t);++serial.current}},[token])
 const busy=sending||!!info?.busy||!!error
 async function act(op,target=''){
  if(busy)return
  const impact=op==='upgrade'||op==='local'?'将重建主控并发布配套 Agent。成功后清理旧镜像，请先备份数据库和密钥。':op==='sync'?'将重新发布镜像内的 Agent，替换不同的手工版本。':op==='restart'?'面板和 Agent 连接会短暂中断。':op==='core'?'仅替换新安装使用的核心，已运行的节点保持原版本。':''
  if(op!=='check'&&!confirm(labels[op]+' '+target+'？\n'+impact))return
  S(true);err('');say('')
  try{await query(op,target);say('任务已提交。服务切换期间页面会自动重连。');await refresh()}
  catch(e){err(String(e).replace(/^Error:\s*/,''))}finally{S(false)}
 }
 const valid=(v:string)=>/^v[0-9]{1,6}\.[0-9]{1,6}\.[0-9]{1,6}$/.test(v)
 return <>
 <section><div className="line"><h2>运行环境</h2><button onClick={refresh}>重新连接</button></div>
 {error&&<p className="error">{error}</p>}{note&&<p>{note}</p>}
 {!info&&!error&&<p>正在读取本机维护状态…</p>}
 {info&&<><div className="grid">{[['当前主控',info.current.version||short(info.current.id)||'未知'],['架构',info.arch],['Docker',info.docker],['部署盘可用',(info.free/1073741824).toFixed(1)+' GiB']].map(([title,x])=><div className="card" key={title}><small>{title}</small><b>{x}</b></div>)}</div>
 <p>{data.origin} · {info.busy?'正在执行维护任务':'空闲'}</p>
 {info.containers?.map(c=><p key={c.name}><strong>{c.name}</strong> · {c.state} · {c.uptime}</p>)}
 <button disabled={busy} onClick={()=>act('restart')}>重启主控</button></>}
 </section>
 {info&&<>
 <section><h2>主控版本</h2>
 {info.repo?<><p>发行源 ghcr.io/{info.repo} · 最新稳定版 {info.latest||'未检查'}</p>
 <div className="line"><button disabled={busy} onClick={()=>act('check')}>检查新版本</button>
 <label>目标版本<input placeholder="v0.1.0" value={version} onChange={e=>V(e.target.value)}/></label>
 {info.latest&&<button onClick={()=>V(info.latest)}>填写最新版</button>}
 <button className="primary" disabled={busy||!valid(version)||version===info.current.version} onClick={()=>act('upgrade',version)}>更新主控</button></div></>:<p>此安装未绑定发行仓库，可使用宿主机已导入的可信镜像。</p>}
 <p className="muted">更新前请在「版本与备份」导出数据。更新成功后，在线 Agent 将按需升级，离线机器下次连接时补齐。</p>
 {info.local.id?<button disabled={busy} onClick={()=>act('local',info.local.id)}>安装本地镜像 {info.local.version} · {short(info.local.id)}</button>:<small>未发现其他已导入的本机架构 nodesub:ci 镜像。</small>}</section>
 <section><h2>Agent 与安装文件</h2>
 {Object.entries(info.hashes).map(([file,digest])=><p key={file}>{file}<br/><code style={{overflowWrap:'anywhere'}}>{String(digest)}</code></p>)}
 <button disabled={busy||!info.current.bundle} onClick={()=>act('sync')}>同步镜像内 Agent</button>
 <div className="line"><label>Biao-Box 版本<input value={core} placeholder="v1.0.2" onChange={e=>C(e.target.value)}/></label><select value={arch} onChange={e=>A(e.target.value)}><option>amd64</option><option>arm64</option></select>
 <button disabled={busy||!valid(core)||!info.hashes['agent-'+arch]} onClick={()=>act('core',core+'/'+arch)}>准备核心安装包</button></div></section>
 <section><h2>主控证书</h2><p>{info.auto?'自动续期':info.certificate?'手动导入':'外部反代管理'}</p><pre style={{whiteSpace:'pre-wrap'}}>{info.certificate}</pre>
 {info.auto&&<button disabled={busy} onClick={()=>act('renew')}>立即检查续期</button>}</section>
 <section><h2>维护记录</h2><p className="muted">最近 30 条宿主机操作。原始日志仅在服务器本地可见。</p>{!info.history.length&&<p>暂无维护记录</p>}{info.history.map((x,i)=><p key={i}>{new Date(x.at*1000).toLocaleString()} · {labels[x.op]} {short(x.target)} · {x.state}</p>)}</section>
 </>}
 </>
}
