import {matcher,youtubeList} from './matching.js'
import {spotifyPlaylist} from './niko.js'
import {distinctTracks} from './library-tools.js'

export const starter='https://raw.githubusercontent.com/subish345/nova-rust/main/apps/ui/public/demo/nova.xspf'
export const defaultsLists=[
  ['37i9dQZEVXbMDoHDwVN2tF','Top 50 - Global'],
  ['37i9dQZEVXbLZ52XmnySJg','Top 50 - India'],
  ['37i9dQZF1DXcBWIGoYBM5M','Today’s Top Hits']
]
export const publicNames={commons:'Wikimedia Commons',ytMusic:'YouTube Music',spotify:'Spotify',apple:'iTunes',youtube:'YouTube',jellyfin:'Jellyfin',emby:'Emby'}
export const norm=s=>String(s||'').normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{M}\p{N}]+/gu,' ').trim()
export function mixRows(pages,filter='all',audioOnly=true){
  const seen=new Set(),songs=new Set(),results=[]
  for(const rows of pages)for(const r of rows||[]){
    const kind=r.kind||'song'
    if(!r.title||!r.key||!r.provider||!norm(r.title))continue
    if(kind==='video'&&audioOnly)continue
    if(filter!=='all'&&filter!==(kind==='video'?'song':kind))continue
    const id=JSON.stringify([r.provider,kind,String(r.key)])
    if(seen.has(id))continue
    seen.add(id)
    // Only collapse cross-catalog song duplicates when both have durations.
    if(kind==='song'&&r.ms&&r.artist){
      const fingerprint=JSON.stringify([norm(r.title),norm(r.artist),Math.round(r.ms/1000),norm(r.album)])
      if(songs.has(fingerprint))continue
      songs.add(fingerprint)
    }
    results.push({...r,kind})
  }
  return results
}

// On-device content-based recommender. Fit a linear preference vector from
// implicit feedback and compare it with each song's normalized features.
export function personalMix(tracks,state,day,limit=18){
  const likes=new Set(state.likes),blocked=new Set(state.dislikes)
  const recent=new Set((state.history||[]).slice(0,12)),profile=new Map()
  const examples=distinctTracks(tracks).map(t=>{
    const features=[['artist',2],['album',1],['genre',1.5]]
      .filter(([k])=>t[k]).map(([k,x])=>[k+':'+norm(t[k]),x])
    const length=Math.hypot(...features.map(([,x])=>x))||1
    const vector=features.map(([k,x])=>[k,x/length])
    const weight=blocked.has(t.id)?-4:(likes.has(t.id)?3:0)+Math.log1p(Math.min(30,state.counts?.[t.id]||0))
    if(weight)for(const [k,x] of vector)profile.set(k,(profile.get(k)||0)+x*weight)
    return {t,vector}
  })
  const ranked=examples.filter(({t})=>!blocked.has(t.id)).map(({t,vector})=>{
    const similarity=vector.reduce((n,[k,x])=>n+x*(profile.get(k)||0),0)
    let seed=5381
    for(const ch of day+t.id)seed=(Math.imul(seed,33)^ch.codePointAt(0))>>>0
    return {t,score:similarity+(Math.imul(seed,2654435761)>>>0)/4294967296-(recent.has(t.id)?4:0)}
  }).sort((a,b)=>b.score-a.score)
  const artists=new Set(),primary=[],rest=[]
  for(const {t} of ranked){
    const key=norm(t.artist)
    if(artists.has(key))rest.push(t.id)
    else {artists.add(key);primary.push(t.id)}
  }
  return primary.concat(rest).slice(0,limit)
}

export function feedClient(call,{clock=Date.now,wait=ms=>new Promise(done=>setTimeout(done,ms)),storage}={}){
  const pending=new Map(),memory=new Map()
  function get(method,params,force=false){
    const persist=method==='ytReleases'
    const key='nova.feed.v1.'+JSON.stringify([method,params])
    if(pending.has(key))return pending.get(key)
    let hit=memory.get(key)
    if(!hit&&persist)try{
      const cached=JSON.parse(storage?.getItem(key))
      if(cached?.time&&Array.isArray(cached.items))hit=cached
    }catch{/* missing or damaged snapshot */}
    const ttl=persist||method==='publicSpotify'?1800000:300000
    if(!force&&hit&&clock()-hit.time<ttl&&clock()>=hit.time)return Promise.resolve(hit)
    const current=async()=>{
      const args={...params,date:new Date(clock()).toISOString().slice(0,10).replaceAll('-','')}
      let page
      try{page=await call(method,args)}
      catch(e){
        if(!/could not reach|unavailable|timeout/i.test(String(e.message||e)))throw e
        await wait(500+Math.random()*350)
        page=await call(method,args)
      }
      const result={items:page.items,name:page.name,time:clock()}
      if(!Array.isArray(result.items))throw Error('Invalid metadata')
      if(memory.size>=40)memory.delete(memory.keys().next().value)
      memory.set(key,result)
      if(persist)try{storage?.setItem(key,JSON.stringify(result))}catch{/* memory only */}
      return result
    }
    const job=current().catch(e=>{
      if(hit)return {...hit,stale:true}
      throw e
    }).finally(()=>pending.delete(key))
    pending.set(key,job)
    return job
  }
  return {get}
}

export function createBlend({m,call,account,render,mergeTracks,go,transport,toast,apply,choose}){
  let storage
  try{storage=window.localStorage}catch{}
  const api=feedClient(call,{storage})
  let timer,generation=0,homeId=0,lastAuto=0
  const redraw=page=>{if(m.page===page)render()}
  const lists=()=>m.settings.spotifyLists||defaultsLists
  function reset(){
    generation++;homeId++;clearTimeout(timer);m.blend=null;m.fresh=null;m.publicLists=null
  }
  function home(force=false){
    const id=++homeId,p=m.settings,country=p.market
    if(p.ytGuest){
      m.fresh={...m.fresh,loading:true}
      api.get('ytReleases',{country},force).then(page=>{
        if(homeId!==id)return
        m.fresh={...page,items:mixRows([page.items],'album').slice(0,30)}
        redraw('home')
      }).catch(()=>{if(homeId===id){m.fresh={items:[],error:true};redraw('home')}})
    }
    if(p.spotifyPublic){
      m.publicLists=lists().map(([key,title])=>({provider:'spotify',kind:'playlist',key,title}))
      for(const entry of m.publicLists){
        api.get('publicSpotify',{key:entry.key},force).then(page=>{
          if(homeId!==id)return
          entry.title=page.name||entry.title;entry.count=page.items.length;entry.songs=page.items;entry.stale=page.stale
          redraw('home')
        }).catch(()=>{if(homeId===id){entry.failed=true;redraw('home')}})
      }
    }
    redraw('home')
  }
  function search(force=false){
    const id=++generation
    clearTimeout(timer)
    const q=m.query.trim().slice(0,200),p=m.settings,country=p.market,filter=m.scope||'all'
    const local=filter==='device'||!q||(!force&&(!p.autoSearch||q.length<2))
    const state=m.blend={q,loading:!local,errors:[],pages:{},stale:false}
    if(local)return
    const current=()=>generation===id&&m.page==='search'&&m.query.trim().slice(0,200)===q
    const start=async()=>{
      if(!current())return
      const jobs=[]
      function run(name,fn){
        jobs.push(Promise.resolve().then(fn).catch(()=>{
          if(current())state.errors.push(publicNames[name]||name)
        }).finally(()=>{if(current())render()}))
      }
      let playlist
      if(p.ytGuest&&q.startsWith('https://')){
        try{playlist=youtubeList(q)}catch{}
        if(playlist)state.pages.lists=[{title:'Open YouTube Music playlist',key:'VL'+playlist,kind:'playlist',provider:'ytMusic'}]
      }
      if(p.spotifyPublic&&/^(?:spotify:playlist:|https:\/\/open\.spotify\.com\/)/i.test(q)){
        try{playlist=spotifyPlaylist(q)}catch{}
        if(playlist)state.pages.lists=[{title:'Open Spotify playlist',key:playlist,kind:'playlist',provider:'spotify'}]
      }
      if(!playlist&&!/^https?:\/\//i.test(q)){
        if(p.ytGuest)run('ytMusic',async()=>{
          const data=await api.get('ytSearch',{country,q},force)
          if(current()){state.pages.yt=data.items;state.stale||=!!data.stale}
        })
        if(p.archiveSearch&&q.length>=3&&['all','song'].includes(filter))run('commons',async()=>{
          const page=await api.get('commons',{q},force)
          if(current())state.pages.archive=page.items.filter(t=>!m.get(t.id)&&!m.tracks.some(x=>x.savedFrom===t.id)).map(t=>({...t,key:t.id,kind:'song',provider:'commons'}))
        })
        if(p.appleGuest&&filter!=='playlist'){
          const method=filter==='artist'?'artists':filter==='album'?'albums':'catalog'
          run('apple',async()=>{
            const page=await api.get(method,{country,q},force)
            if(!current())return
            state.pages.apple=page.items.map(r=>({...r,provider:'apple',kind:r.kind==='musicArtist'?'artist':r.kind||'song',year:r.released?.slice(0,4)}))
            state.stale||=!!page.stale
          })
        }
        if(p.spotifyPublic){
          const rows=(m.publicLists||lists().map(([key,title])=>({provider:'spotify',kind:'playlist',key,title})))
          state.pages.top=rows.flatMap(row=>row.songs||[]).filter(r=>norm(q).split(' ').every(w=>norm(r.title+' '+r.artist).includes(w)))
          state.pages.lists=rows.filter(r=>norm(q).split(' ').every(w=>norm('spotify '+r.title+' playlist').includes(w)))
        }
        for(const source of ['spotify','youtube']){
          if(account()[source]&&['all','song'].includes(filter))run(source,async()=>{
            const page=await call(source,{q})
            if(current()&&account()[source])state.pages[source]=page.items.map(r=>({...r,provider:source,kind:'song'}))
          })
        }
        for(const source of ['jellyfin','emby'])if(account()[source])run(source,async()=>{
          const page=await call('serverPage',{source,q})
          if(current()&&account()[source])await mergeTracks(page.items)
        })
      }
      await Promise.all(jobs)
      if(current()){state.loading=false;render()}
    }
    if(force)return start()
    const delay=Math.max(400,1500-(Date.now()-lastAuto))
    timer=setTimeout(()=>{lastAuto=Date.now();start()},delay)
  }
  function cancel(){generation++;clearTimeout(timer)}
  async function collection(row,force=false){
    const detail={name:row.title,entry:row,loading:true,results:[]}
    if(force)m.detail=detail
    else go('collection',detail)
    render()
    const method=row.provider==='spotify'?'publicSpotify':row.provider==='apple'?'albumSongs':'ytCollection'
    try{
      const page=await api.get(method,{key:String(row.key),country:m.settings.market},force)
      detail.results=page.items.map(r=>({...r,provider:row.provider,kind:'song'}))
      detail.name=page.name||detail.name;detail.stale=page.stale
    }catch(e){detail.error=String(e.message||e)}
    finally{detail.loading=false;if(m.detail===detail)redraw('collection')}
  }
  async function action(act,v){
    const entry=m.cards?.get(v)
    switch(act){
      case 'mixRetry':return search(true)
      case 'mixReload':return home(true)
      case 'mixScope':m.scope=v;m.limit=100;search();render();if(!m.query)document.querySelector('#search')?.focus();return
      case 'mixCollection':return collection(m.detail.entry,true)
      case 'mixMore':m.limit+=30;return render()
      case 'mixOpen':{
        if(!entry)return
        if(entry.kind==='artist'){
          m.query=entry.title;m.scope='song';go('search');return search(true)
        }
        if(entry.kind==='album'||entry.kind==='playlist')return collection(entry)
        if(entry.provider==='commons'&&entry.publicDomain&&entry.src){
          await mergeTracks([entry])
          return transport('play',{ids:[entry.id],index:0})
        }
        const match=matcher(m.tracks)(entry)
        if(match)return transport('play',{ids:[match.id],index:0})
        return choose(entry)
      }
      case 'mixPlay':case 'mixSave':{
        const ids=m.lists.matched||[]
        if(!ids.length)return toast('No matching copies available')
        if(act==='mixPlay')return transport('play',{ids,index:0})
        const saved=ids.filter(x=>!m.get(x).remote||m.get(x).publicDomain)
        if(!saved.length)return toast('Save a local copy before importing')
        await apply('create',{name:m.detail.name.slice(0,75),ids:saved})
        toast('Saved '+saved.length+' available tracks')
        return render()
      }
    }
  }
  return {home,search,action,cancel,reset}
}
