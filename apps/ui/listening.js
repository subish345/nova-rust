// Replay is based on elapsed listening time, independent of seeking or song length.
// Only local track IDs and durations are stored. Each year has twelve month buckets.
export function recordTime(stats,id,ms,now=new Date()){
  if(!(ms>0)||!id)return
  const year=now.getFullYear()
  const entry=stats[year]??={months:Array(12).fill(0),tracks:{}}
  entry.months[now.getMonth()]+=ms
  if(Object.hasOwn(entry.tracks,id)||Object.keys(entry.tracks).length<10000)entry.tracks[id]=(entry.tracks[id]||0)+ms
  for(const key of Object.keys(stats))if(+key<year-1)delete stats[key]
}

export function replay(year,stats,byId){
  const entry=stats[year]
  if(!entry)return null
  const songs=Object.entries(entry.tracks).filter(([id])=>byId.has(id)).sort((a,b)=>b[1]-a[1])
  const artists=new Map()
  for(const [id,ms] of songs){
    const {artist}=byId.get(id)
    if(artist)artists.set(artist,(artists.get(artist)||0)+ms)
  }
  const total=entry.months.reduce((a,b)=>a+b,0)
  const top=[...artists].sort((a,b)=>b[1]-a[1])[0]?.[0]||''
  const number=Math.floor(total/(total<60000?1000:60000))
  const span=number.toLocaleString()+' '+(total<60000?'second':'minute')+(number===1?'':'s')
  const song=byId.get(songs[0]?.[0])?.title||''
  const summary=['Nova Replay '+year,span,top,song].filter(Boolean).join(' · ')
  return {top,span,song,months:entry.months,summary,ids:songs.slice(0,20).map(([id])=>id)}
}

// Keep saved copies associated with their playlists after a private session ends.
export function portableState(state,tracks){
  const copies=new Map(tracks.filter(t=>t.savedFrom&&!t.remote).map(t=>[t.savedFrom,t.id]))
  if(!copies.size)return state
  const id=key=>copies.get(key)||key
  const queue=list=>list.map(t=>({...t,id:id(t.id)}))
  const total=values=>{
    const result={}
    for(const [k,n] of Object.entries(values))result[id(k)]=(result[id(k)]||0)+n
    return result
  }
  return {...state,queue:queue(state.queue),undo:state.undo?{...state.undo,queue:queue(state.undo.queue)}:undefined,
    playlists:state.playlists.map(p=>({...p,tracks:p.tracks.map(id)})),
    likes:[...new Set(state.likes.map(id))],dislikes:[...new Set(state.dislikes.map(id))],
    history:state.history.map(id),counts:total(state.counts),listenedMs:total(state.listenedMs)}
}
