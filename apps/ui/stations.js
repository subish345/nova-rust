import {distinctTracks} from './library-tools.js'
import {moods} from './niko.js'

const norm=s=>String(s||'').normalize('NFKC').trim().toLowerCase()
function variation(s){
  let x=2166136261
  for(let i=0;i<s.length;i++)x=Math.imul(x^s.charCodeAt(i),16777619)
  x=Math.imul(x^(x>>>16),0x45d9f3b)
  return ((x^(x>>>16))>>>0)/4294967296
}
export function station(m,kind,seed,day=new Date().toLocaleDateString('sv-SE')){
  const {likes,dislikes,history,counts}=m.state
  const blocked=new Set(dislikes),liked=new Set(likes),recent=new Set(history.slice(0,50))
  const artists=new Map(m.settings.nikoTaste||[]),genres=new Map(),ids=new Set()
  const pool=distinctTracks(m.tracks)
  const weights=m.settings.freshPicks?recent:new Set()
  function add(map,key,n){if(key)map.set(key,(map.get(key)||0)+n)}
  const hidden=t=>blocked.has(t.id)||blocked.has(t.savedFrom)
  const plays=t=>(counts[t.id]||0)+(t.savedFrom?counts[t.savedFrom]||0:0)
  const favorite=t=>liked.has(t.id)||liked.has(t.savedFrom)
  for(const t of pool){
    if(hidden(t))continue
    const w=(favorite(t)?5:0)+Math.min(plays(t),5)
    add(artists,norm(t.artist),w);add(genres,norm(t.genre),w)
  }
  const rules=seed?Object.values(moods).filter(r=>r.test([seed.title,seed.genre,seed.album].join(' '))):[]
  const ranked=[]
  for(const t of pool){
    if(hidden(t)||t.id===seed?.id||(seed&&t.savedFrom===seed.id)||weights.has(t.id)||weights.has(t.savedFrom))continue
    if(kind==='air'?!t.remote:kind==='radio'?(!seed.remote&&t.remote):t.remote)continue
    if(kind==='fresh'&&(plays(t)||recent.has(t.id)||recent.has(t.savedFrom)))continue
    if(kind==='repeat'&&!plays(t)&&!favorite(t))continue
    const artist=norm(t.artist),genre=norm(t.genre)
    let score=variation([day,kind,seed?.id,m.rotation||0,t.id].join('|'))*9
    score+=Math.min(8,artists.get(artist)||0)+Math.min(5,genres.get(genre)||0)
    if(kind==='radio'){
      if(artist&&artist===norm(seed.artist))score+=22
      if(genre&&genre===norm(seed.genre))score+=16
      if(t.album&&t.album===seed.album)score+=4
      if(rules.some(r=>r.test([t.title,t.genre,t.album].join(' '))))score+=9
    }
    if(kind==='repeat')score+=Math.log2(1+plays(t))*7+(favorite(t)?8:0)
    else score+=(favorite(t)?4:0)+(plays(t)?0:3)-(recent.has(t.id)?6:0)
    ranked.push({t,artist,score})
  }
  const later=[],seen=new Set()
  for(const {t,artist} of ranked.sort((a,b)=>b.score-a.score)){
    if(artist&&seen.has(artist))later.push(t.id)
    else {ids.add(t.id);seen.add(artist)}
    if(ids.size===24)break
  }
  return [...ids,...later].slice(0,24)
}
export const shelves=[
  ['daily','Daily discovery','Your library, remixed each day','Sparkles'],
  ['fresh','First listen','Tracks you haven’t played yet','Headphones'],
  ['repeat','On repeat','Your likes and most played','Heart'],
  ['air','Discovery radio','Stream from connected sources','Radio']
]

// Store bounded artist affinities only. Import replaces the previous profile.
// Playback counts, song URLs and account settings never cross this boundary.
export function importTaste(raw){
  if(typeof raw!=='string'||raw.length>8*1024*1024)throw Error('Choose a Niko backup up to 8 MiB')
  const data=JSON.parse(raw.replace(/^\uFEFF/,''))
  if(data?.app!=='nikomusic'||(data.version??1)!==1||!Array.isArray(data.listening))throw Error('Choose a Niko Music v1 listening backup')
  const stats=new Map()
  const number=n=>Number.isSafeInteger(n)&&n>0?Math.min(n,1e10):0
  for(const month of data.listening){
    if(!Array.isArray(month?.tracks))continue
    for(const t of month.tracks){
      if(typeof t?.artist!=='string'||t.artist.length>160)continue
      const name=norm(t.artist)
      if(!name)continue
      const points=number(t.plays)+number(t.ms)/120000-number(t.earlySkips)*2
      stats.set(name,(stats.get(name)||0)+points)
    }
  }
  const profile=[...stats].filter(([,n])=>n>0).sort((a,b)=>b[1]-a[1]).slice(0,200)
    .map(([artist,n])=>[artist,Math.min(8,Math.ceil(Math.log2(1+n)*2))])
  if(!profile.length)throw Error('This backup has no artist listening data.')
  return profile
}

export function tasteSummary(m,mood){
  const skip=new Set(m.state.dislikes)
  const ids=[...new Set([...m.state.likes,...m.state.history,...m.picks])]
  const topTracks=ids.filter(id=>!skip.has(id)).map(id=>m.get(id)).filter(t=>t?.artist&&t.title)
    .slice(0,12).map(t=>({title:t.title.slice(0,100),artist:t.artist.slice(0,100)}))
  const likedArtists=(m.settings.nikoTaste||[]).slice(0,12).map(([name])=>name.slice(0,100))
  if(!likedArtists.length&&!topTracks.length)throw Error('Add or like music to personalize your suggestions.')
  return {topTracks,likedArtists,mood:mood.trim().slice(0,100)}
}
export async function recommend(server,profile,request=fetch){
  const u=new URL(server)
  if((u.protocol!=='https:'&&!(u.protocol==='http:'&&u.hostname==='127.0.0.1'))||u.username||u.password||u.pathname!=='/'||u.search||u.hash)throw Error('Enter your Nova server HTTPS origin.')
  const abort=new AbortController(),timeout=setTimeout(()=>abort.abort(),25000)
  try{
    const res=await request(u.origin+'/api/ai/recommend',{method:'POST',redirect:'error',credentials:'omit',signal:abort.signal,headers:{'Content-Type':'application/json'},body:JSON.stringify(profile)})
    if(!res.ok)throw Error('Recommendation server unavailable.')
    const data=await res.json()
    const list=key=>Array.isArray(data[key])?data[key].filter(v=>typeof v==='string'&&v.trim()&&v.length<=180).slice(0,8):[]
    const queries=[...new Set([...list('queries'),...list('artists')])]
    if(!data.enabled||!queries.length)throw Error('No suggestions returned. Check that AI recommendations are enabled on the server.')
    return queries
  }finally{clearTimeout(timeout)}
}
