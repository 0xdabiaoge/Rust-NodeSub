import React,{useState,useEffect} from 'react'
const pairs=(x:any)=>Object.entries<any>(x||{})
export function Catalog({data,token,refresh,E}:any){
 const [items,setItems]=useState<any>({})
 const [selected,setSelected]=useState<string[]>([])
 const [filter,setFilter]=useState('')
 const [page,setPage]=useState(0)
 const [member,setMember]=useState('')
 const [busy,setBusy]=useState(false)
 const headers={Authorization:'Bearer '+token,'Content-Type':'application/json'}
 async function load(){
  const r=await fetch('/api/catalog',{headers})
  if(!r.ok)throw Error('节点库读取失败')
  setItems(await r.json())
 }
 useEffect(()=>{load().catch(e=>E(String(e).replace(/^Error:\s*/,'')))},[data])
 const list=pairs(items).filter(([id,x])=>[x.name,x.host,x.protocol,x.override?.name,x.override?.tags,...x.sources.map(k=>data.sources[k]?.name)].join(' ').toLowerCase().includes(filter.toLowerCase()))
 const start=Math.min(page,Math.max(0,Math.floor((list.length-1)/50)*50))
 const visible=list.slice(start,start+50)
 async function submit(e){
  e.preventDefault()
  const op=e.nativeEvent.submitter.value,f=new FormData(e.currentTarget)
  const ids=selected
  const settings={name:f.get('name'),tags:f.get('tags'),hidden:f.has('hidden')}
  if(!ids.length||busy)return
  if(op==='override'&&ids.length!==1)return
  if(!confirm('确认更新选中的 '+ids.length+' 个节点？'))return
  setBusy(true)
  try{
   const r=await fetch('/api/action',{method:'POST',headers,body:JSON.stringify({op,id:member,data:{ids,settings}})})
   if(!r.ok)throw Error(await r.text())
   setSelected([]);await refresh();await load();E('已更新节点')
  }catch(e){E(String(e).replace(/^Error:\s*/,''))}finally{setBusy(false)}
 }
 const current=selected.length===1?items[selected[0]]?.override:null
 return <section><h2>统一外部节点库</h2><p>同一连接按参数指纹归并，保留全部来源。手工名称、标签和隐藏状态独立保存。参数更换会产生新身份。成员整源订阅和单独分配取并集。</p>
 <input placeholder="搜索地址、协议、原名、标签或来源" value={filter} onChange={e=>{setFilter(e.target.value);setPage(0)}}/>
 <div className="line"><button onClick={()=>setSelected(Array.from(new Set([...selected,...visible.map(([k])=>k)])))}>选中本页</button><button onClick={()=>setSelected([])}>清空选择</button>共 {list.length} 个 · 已选 {selected.length}</div>
 <table><thead><tr><th>选择</th><th>名称 / 原名</th><th>地址</th><th>协议</th><th>来源</th><th>标签</th><th>单独分配</th></tr></thead>
 <tbody>{visible.map(([id,x])=><tr key={id}><td><input type="checkbox" checked={selected.includes(id)} onChange={e=>setSelected(e.target.checked?[...selected,id]:selected.filter(k=>k!==id))}/></td><td>{x.override?.hidden?'隐藏 · ':''}{x.override?.name||x.name}<small> {x.override?.name&&x.name}</small></td><td>{x.host||'—'}</td><td>{x.protocol||'原始 URI'}</td><td>{x.sources.map(k=>data.sources[k]?.name).join(' / ')}</td><td>{x.override?.tags}</td><td>{pairs(data.members).filter(([,m])=>m.selected.includes(id)).map(([,m])=>m.name).join(' / ')}</td></tr>)}</tbody></table>{!list.length&&<div className="empty">{pairs(items).length?"没有符合搜索条件的节点":"节点库还是空的"}</div>}
 <div className="line"><button disabled={!start} onClick={()=>setPage(start-50)}>上一页</button><button disabled={start+50>=list.length} onClick={()=>setPage(start+50)}>下一页</button></div>
 <form onSubmit={submit}><fieldset disabled={!selected.length||busy}>
 <div key={selected.length===1?selected[0]:'batch'}>{selected.length===1&&<><input name="name" placeholder="自定义名称，留空使用上游名称" defaultValue={current?.name}/><input name="tags" placeholder="标签" defaultValue={current?.tags}/><label><input type="checkbox" name="hidden" defaultChecked={current?.hidden}/> 隐藏</label><button value="override">保存覆盖</button></>}</div>
 <button value="hide">隐藏</button> <button value="unhide">显示</button> <button value="clearOverride">恢复上游</button>
 <select value={member} onChange={e=>setMember(e.target.value)}><option value="">选择成员</option>{pairs(data.members).map(([id,m])=><option key={id} value={id}>{m.name}</option>)}</select>
 <button value="collect" disabled={!member}>单独分配</button> <button value="uncollect" disabled={!member}>取消单独分配</button>
 </fieldset></form></section>
}
export function Stages({value}){
 const [order,O]=useState((value||'tags,filter,dedup,rename,sort').split(','))
 const labels={tags:'自动标签',filter:'筛选',dedup:'去重',rename:'重命名',sort:'排序'}
 function move(from,to){
  if(from<0||from>=order.length||to<0||to>=order.length||from===to)return
  const next=[...order];const [key]=next.splice(from,1);next.splice(to,0,key);O(next)
 }
 return <div className="line"><input type="hidden" name="order" value={order.join(',')}/>{order.map((k,i)=><span key={k} draggable onDragStart={e=>e.dataTransfer.setData('text/plain',k)} onDragOver={e=>e.preventDefault()} onDrop={e=>{e.preventDefault();move(order.indexOf(e.dataTransfer.getData('text/plain')),i)}}><button type="button" disabled={!i} onClick={()=>move(i,i-1)}>‹</button> {labels[k]} <button type="button" disabled={i===order.length-1} onClick={()=>move(i,i+1)}>›</button></span>)}</div>
}
