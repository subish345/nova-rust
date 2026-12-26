// Guest metadata only. Neither account responses nor playback URLs enter these caches.
export const catalogTypes={catalog:'Songs',albums:'Albums & films',artists:'Artists'}
export const guestMethods=new Set([...Object.keys(catalogTypes),'trackDetail','charts','albumSongs','artistSongs'])
const normalized=value=>String(value||'').trim().normalize('NFC').replace(/\s+/gu,' ')
export function guestKey(spec){
  return JSON.stringify(['apple','guest',spec.country,spec.locale,spec.method,normalized(spec.q),spec.key,spec.cursor||''])
}
export function appendPage(state,page,method,cursor){
  const unique=guestMethods.has(method)||['youtube','spotify'].includes(method)
  const id=r=>r.key==null?null:JSON.stringify([method,r.kind,String(r.key)])
  const existing=new Set(state.rows.map(id).filter(Boolean))
  const before=state.rows.length
  for(const row of page.items){
    const key=id(row)
    if(unique&&key&&existing.has(key))continue
    if(key)existing.add(key)
    state.rows.push(row)
  }
  if(cursor)state.cursors.add(cursor)
  const repeated=unique&&page.items.length&&state.rows.length===before
  state.next=page.next&&!repeated&&!state.cursors.has(page.next)?page.next:null
}
export function latest(rows){
  const seen=new Set()
  return rows.filter(r=>{
    if(!/^\d{4}-\d{2}-\d{2}/.test(r.released)||!Number.isFinite(Date.parse(r.released))||
       !/^\d+$/.test(r.key)||typeof r.title!=='string'||!r.title||seen.has(String(r.key)))return false
    seen.add(String(r.key))
    return true
  }).sort((a,b)=>Date.parse(b.released)-Date.parse(a.released)).slice(0,12)
    .map(r=>({key:String(r.key),title:r.title,artist:typeof r.artist==='string'?r.artist:'',released:r.released.slice(0,10)}))
}
export function discovery(fetchPage,{clock=Date.now,storage,locale='en'}={}){
  const cache=new Map(),pending=new Map(),suggestions=[]
  let generation=0,lastScope='',shelf
  function snapshot(spec){
    return cache.get(guestKey({...spec,locale}))
  }
  function request(spec,force=false,suggestion=false){
    if(!guestMethods.has(spec.method))throw Error('Guest catalog only')
    const key=guestKey({...spec,locale})
    if(pending.has(key))return pending.get(key)
    const cached=cache.get(key)
    if(!force&&cached&&clock()-cached.time<300000)return Promise.resolve(cached.page)
    if(suggestion){
      const now=clock()
      while(suggestions.length&&now-suggestions[0]>=60000)suggestions.shift()
      if(suggestions.length>=10)return Promise.reject(Error('Submit a search to see more results'))
      suggestions.push(now)
    }
    const task=Promise.resolve().then(()=>fetchPage(spec)).then(page=>{
      if(!Array.isArray(page.items))throw Error('Invalid catalog response')
      cache.delete(key)
      if(cache.size>=32)cache.delete(cache.keys().next().value)
      cache.set(key,{page,time:clock()})
      return page
    }).finally(()=>pending.delete(key))
    pending.set(key,task)
    return task
  }
  function pause(){
    generation++
    lastScope='';shelf=null
  }
  async function refresh(country,notify,force=false){
    const scope='nova.charts.v1.'+country+'.'+locale
    if(scope!==lastScope){
      lastScope=scope;generation++
      shelf={items:[],time:0,country}
      try{
        const old=JSON.parse(storage?.getItem(scope))
        if(old?.time>0&&old.time<=clock()&&Array.isArray(old.items)){
          shelf.items=latest(old.items)
          if(shelf.items.length)shelf.time=old.time
        }
      }catch{/* Storage is optional. */}
    }
    if(shelf.loading||(!force&&((shelf.time&&!shelf.error&&clock()-shelf.time<1800000)||
       (shelf.error&&clock()-shelf.failedAt<60000))))return notify(shelf)
    const id=++generation
    shelf={...shelf,loading:true,error:''}
    notify(shelf)
    try{
      const page=await request({method:'charts',country},true)
      if(generation!==id)return
      const items=latest(page.items)
      if(!items.length)throw Error('No dated chart releases in this region')
      shelf={items,time:clock(),country}
      try{storage?.setItem(scope,JSON.stringify(shelf))}catch{/* Session only. */}
    }catch(e){
      if(generation!==id)return
      shelf={...shelf,loading:false,error:String(e.message||e),failedAt:clock()}
    }
    notify(shelf)
  }
  return {request,refresh,snapshot,pause}
}
