// Only files already selected by the listener participate. Catalog identifiers
// never double as a playable URL. Unicode marks are retained outside Latin text.
const words=s=>String(s||'').normalize('NFKD').toLowerCase().replace(/([a-z])\p{M}+/gu,'$1')
  .replace(/[^\p{L}\p{M}\p{N}]+/gu,' ').trim()

export function songIndex(tracks){
  const entries=tracks.map(t=>{
    const title=words(t.title),artist=words(t.artist)
    return {t,title,artist,text:[title,artist,words(t.album),words(t.genre),words(t.format)].join(' ')}
  })
  return (query,scope='all')=>{
    const q=words(query),parts=q.split(' ')
    return entries.filter(({t,text})=>(scope==='all'||(scope==='cloud'?t.remote:!t.remote))&&parts.every(w=>text.includes(w)))
      .map(({t,title,artist})=>({t,score:(q?(title===q?80:title.startsWith(q)?55:artist===q?50:artist.startsWith(q)?35:title.includes(q)?25:0):0)+(t.demo?0:t.remote?2:1)}))
      .sort((a,b)=>b.score-a.score).map(x=>x.t)
  }
}

// Walk only subfolders returned by the scoped native client. A second bound
// on visited URLs also stops DAV alias loops. Never infer or probe filenames.
export async function collectLibrary(root,read,progress,cancelled){
  const queue=[root],seen=new Set([root]),unique=new Map()
  let skipped=0,limited=false
  for(let i=0;i<queue.length;i++){
    if(cancelled())return null
    let page
    try{page=await read(queue[i])}
    catch(e){if(!i)throw e;skipped++;continue}
    if(cancelled())return null
    limited||=Boolean(page.truncated)
    for(const row of page.items){
      if(row.folder){
        if(seen.has(row.url))continue
        if(queue.length>=80){limited=true;continue}
        seen.add(row.url);queue.push(row.url)
      }else if(row.remote&&row.id&&row.src){
        unique.set(row.id,row)
        if(unique.size>=3000){limited=true;break}
      }
    }
    progress({done:i+1,folders:queue.length,songs:unique.size})
    if(unique.size>=3000)break
  }
  return {songs:[...unique.values()],skipped,limited}
}

// Queue only files selected from an authorized personal library. Each success
// is committed separately, so retries can re-use already downloaded copies.
export async function downloadQueue(songs,tracks,download,commit,progress,stopped){
  const saved=new Map(tracks.filter(t=>t.savedFrom&&!t.remote).map(t=>[t.savedFrom,t.id]))
  const ids=[]
  let reason=''
  for(const [i,song] of songs.entries()){
    if(stopped())break
    if(!song.remote||!song.id?.startsWith('net-')||!song.src?.startsWith('https://'))continue
    progress(i+1,songs.length)
    if(!saved.has(song.id)){
      try{
        const file=await download(song)
        if(!file?.id||file.remote)throw Error('Download unavailable')
        const copy={...file,title:song.title,artist:song.artist,album:song.album,savedFrom:song.id}
        await commit(copy)
        saved.set(song.id,copy.id)
      }catch(error){reason=String(error.message||error);break}
    }
    ids.push(saved.get(song.id))
  }
  return {ids,reason}
}
