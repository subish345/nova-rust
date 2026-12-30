// Preserve version names, non-Latin letters and all credited artists. Prefer
// missing a match to queuing a remix or a cover that happens to share a title.
const fold = s => String(s||'').normalize('NFKC').toLowerCase()
  .replace(/[’'‘]/gu,'').replace(/[^\p{L}\p{M}\p{N}]+/gu,' ').trim()
function identity(row){
  let {title,artist} = row
  if(!artist || !title)return ''
  artist=artist.replace(/ - Topic$/i,'')
  // Only strip a video prefix when it repeats the channel's actual credit.
  const parts=title.split(/ [–—-] /u)
  if(parts.length>1 && fold(parts[0])===fold(artist))title=parts.slice(1).join(' - ')
  const split=title.match(/^(.*?)\s*[([](?:feat\.?|ft\.?|featuring)\s+([^\])]+)[\])]$/iu)
  if(split){title=split[1];artist+=', '+split[2]}
  const credits=artist.split(/\s+(?:feat\.?|ft\.?|featuring)\s+|[,;]\s*/iu).map(fold).filter(Boolean).sort()
  const name=fold(title)
  if(!name||!credits.length||['unknown artist','my files'].includes(credits[0]))return ''
  return JSON.stringify([name,credits])
}
export function matcher(tracks){
  const index=new Map()
  for(const t of tracks){
    const key=identity(t)
    if(!key)continue
    if(!index.has(key))index.set(key,[])
    index.get(key).push(t)
  }
  return song=>{
    const choices=(index.get(identity(song))||[]).filter(t=>!song.ms||!t.duration||Math.abs(song.ms-1000*t.duration)<=3000)
    if(choices.length===1)return choices[0]
    const offline=choices.filter(t=>t.savedFrom&&choices.some(x=>x.id===t.savedFrom))
    if(choices.length===2&&offline.length===1)return offline[0]
    const album=fold(song.album)
    const exact=choices.filter(t=>album&&fold(t.album)===album)
    if(exact.length===1)return exact[0]
  }
}

// Import only descriptive fields from the listener's own Spotify account export.
export function spotifyLists(raw){
  let data
  try{data=JSON.parse(raw.replace(/^\uFEFF/,''))}catch{throw Error('Choose a Spotify JSON file')}
  const value=x=>typeof x==='string'?x.trim().slice(0,250):''
  const lists=[]
  const add=(name,items)=>{
    if(!Array.isArray(items))return
    const rows=[]
    for(const item of items){
      const t=item?.track&&typeof item.track==='object'?item.track:item
      const title=value(t?.trackName)||value(t?.track)
      const artist=value(t?.artistName)||value(t?.artist)
      if(!title||!artist)continue
      const key=value(t.trackUri||t.uri).match(/^spotify:track:([A-Za-z0-9]{22})$/)?.[1]
      rows.push({title,artist,album:value(t.albumName||t.album),key})
    }
    if(rows.length)lists.push({title:value(name)||'Spotify playlist',rows})
  }
  if(Array.isArray(data?.playlists))for(const list of data.playlists)add(list?.name,list?.items)
  add('Liked Songs',data?.tracks)
  if(!lists.length)throw Error('Choose an unzipped Spotify playlist or library JSON file with songs')
  return lists
}
export function youtubeList(raw){
  let id=raw.trim()
  if(id.includes('/')){
    try{
      const u=new URL(id)
      id=u.protocol==='https:'&&['youtube.com','music.youtube.com','www.youtube.com','m.youtube.com','youtu.be'].includes(u.hostname)?u.searchParams.get('list')||'':''
    }catch{id=''}
  }
  if(!/^[A-Za-z0-9_-]{8,100}$/.test(id))throw Error('Enter a public YouTube playlist link or ID')
  return id
}

// Count time actually playing, never a seek distance or a background gap.
export function listenCounter(){
  let session
  return ({enabled,playing,key,duration,now,time})=>{
    if(!enabled||!key){session=null;return}
    if(session?.key!==key)session={key,ms:0,sent:false,last:null}
    if(!playing){session.last=null;return}
    if(!session.start)session.start=time
    if(session.last!=null)session.ms+=Math.min(2000,Math.max(0,now-session.last))
    session.last=now
    if(!session.sent&&duration>=30&&session.ms>=Math.min(240000,duration*500)){
      session.sent=true
      return session.start
    }
  }
}
