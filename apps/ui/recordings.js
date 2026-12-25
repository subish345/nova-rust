import heritage from './heritage.json' with {type:'json'}
import catalog from './recordings.json' with {type:'json'}

// Static metadata only. Browsing and typing never contact the audio host.
export const recordings=[...catalog.slice(0,6),...heritage,...catalog.slice(6)].map(({page,...t})=>({
  ...t,id:'net-pd-'+page,page,publicDomain:true,remote:true,genre:t.genre||'Classical',format:'MP3'
}))

export function offlineCopy(file,track){
  return {...file,title:track.title,artist:track.artist,album:track.album,
    genre:track.genre||file.genre,savedFrom:track.id}
}

// Keep the original logical ID for likes, playlist membership and queue changes.
// Only the player receives the local path in place of the stream URL.
export function playableQueue(queue,tracks,byId){
  const saved=new Map(tracks.filter(t=>!t.remote&&t.savedFrom).map(t=>[t.savedFrom,t.src]))
  return queue.map(({id})=>{
    const t=byId.get(id)
    return t.remote&&saved.has(id)?{...t,src:saved.get(id)}:t
  })
}

export function recordCover(t,cls){
  const seed=Number(t.page)||0
  const hue=[265,147,236,327,175,31,306,213][(seed^(seed>>>6))%8]
  return `<span class="cover recordArt ${cls}" style="--h:${hue};--tilt:${seed%170}deg" aria-hidden="true"></span>`
}
