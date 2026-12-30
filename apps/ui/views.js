import {matcher} from './matching.js'
import {mixRows,personalMix,norm,publicNames,defaultsLists} from './blend.js'
import {station,shelves} from './stations.js'
import {moods} from './niko.js'
import {replay} from './listening.js'
import {downloadable,rankings} from './library-tools.js'
import {songIndex} from './playable.js'
import {options,ordered} from './appearance.js'
import {icon as I,logo} from './icons.js'
import {mixes,esc as e,clock,presets} from './model.js'
import {recordings,recordCover} from './recordings.js'
import {android} from './bridge.js'
export const $=s=>document.querySelector(s)
export const btn=(act,label,icon='',cls='',value='',size=19,fill=false)=>`<button class="${cls}" data-act="${act}" data-val="${e(value)}" aria-label="${e(label)}" title="${e(label)}">${icon?I(icon,size,fill):''}${cls.includes('only')?'':'<span>'+e(label)+'</span>'}</button>`
const b=btn
export const ib=(act,label,icon,value='',cls='',size=20,fill=false)=>b(act,label,icon,'only '+cls,value,size,fill)
const tab=(name,icon,key,active='')=>b('page',name,icon,'navlink '+(key===active?'active':''),key,20)
const band=(name,end='')=>`<div class="band"><h2>${e(name)}</h2>${end}</div>`
export const input=(key,label,value='',placeholder='',type='text',extra='')=>`<label class="input">${label}<input id="${key}" type="${type}" value="${e(value)}" placeholder="${e(placeholder)}" ${extra}></label>`
const range=(name,value,min,max,step,label='')=>`<input aria-label="${label||name}" type="range" data-range="${name}" min="${min}" max="${max}" step="${step}" value="${value}" style="--pct:${(value-min)/(max-min)*100}%">`
const section=(title,body)=>`<section class="shelf">${band(title)}${body}</section>`
export const cover=(t,cls='')=>t?.publicDomain?recordCover(t,cls):t?.art?`<img class="cover ${cls}" alt="" src="${e(t.art)}" loading="lazy">`:`<span class="cover fallback ${cls}">${I('Music2',24)}</span>`
export const brand=`<button class="brand" data-act="page" data-val="home">${logo}Nova</button>`
const nameplate=t=>`<span class="caption"><strong>${e(t.title)}</strong><small>${e(t.artist)}</small></span>`
const count=ids=>ids.length+' track'+(ids.length===1?'':'s')
export function renderShell(m){
  const {state:s,settings:p,page}=m
  const n=(...args)=>tab(...args,page)
  $('aside').innerHTML=brand+`<div class="rail">
    ${n('Home','House','home')}${n('Explore','Compass','explore')}${n('Search','Search','search')}${n('Your library','Library','library')}
    <div class="rule"></div>
    ${n('Liked songs','Heart','liked')}${n('History','History','history')}${n('Downloads','Download','downloads')}
    <div class="rule"></div>
    <div class="cap">Playlists ${ib('create','Create playlist','Plus')}</div>
    ${s.playlists.map(l=>`<button class="navlink playlist ${page===l.id?'active':''}" data-act="page" data-val="${e(l.id)}">${cover(m.get(l.tracks[0]))}<span>${e(l.name)}</span></button>`).join('')}
    ${s.playlists.length?'':b('create','New playlist','Plus','navlink create')}
    </div>
    <div class="bottom">${n(m.room?'Room '+m.room.code:'Listen together','Users','room')}${n('Settings','Settings','settings')}</div>`
  $('nav').innerHTML=n('Home','House','home')+n('Search','Search','search')+n('Library','Library','library')+n('Liked','Heart','liked')+n('More','Menu','more')
  if(!$('#search'))$('header').innerHTML=`<div class="pager">${ib('back','Go back','ChevronLeft')}${ib('forward','Go forward','ChevronRight')}</div>
    <div class="mobileLogo">${brand}</div>
    <label class="search">${I('Search',19)}<input type="search" id="search" aria-label="Search music" placeholder="Search songs, artists, albums" autocomplete="off"><kbd>Ctrl K</kbd></label>
    <div class="tools">${b('importMenu','Add music','Plus','pill outline',null,18)}
      ${ib('page','Sound settings','SlidersVertical','sound','round')}
      <button data-act="page" data-val="settings" class="avatar" title="Profile and settings" aria-label="Profile and settings"></button></div>`
  $('.avatar').textContent=(p.name||'N').slice(0,1).toUpperCase()
  $('[data-act=back]').disabled=!m.back.length
  $('[data-act=forward]').disabled=!m.forward.length
  $('#search').placeholder=innerWidth<570?'Search all music':'Search songs, artists, albums and playlists'
  if(page!=='search')$('#search').value=''
  $('header').classList.toggle('searching',page==='search')
}
function like(m,id){
  const yes=m.state.likes.includes(id)
  return ib('like',yes?'Unlike':'Like','Heart',id,yes?'liked':'',20,yes)
}
function seek(m){
  return `<div class="seek"><time class="pos">${clock(m.pos)}</time>${range('seek',m.pos,0,m.duration||1,.1,'Seek')}<time class="dur">${clock(m.duration)}</time></div>`
}
function controls(m){
  return `<div class="transport">${ib('shuffle','Shuffle','Shuffle','',m.state.shuffle?'on':'',18)}${ib('prev','Previous','SkipBack','', '',21)}
  ${ib('toggle',m.playing?'Pause':'Play',m.playing?'Pause':'Play','','play',21)}
  ${ib('next','Next','SkipForward','','',21)}${ib('repeat','Repeat '+m.state.repeat,m.state.repeat==='one'?'Repeat1':'Repeat','',m.state.repeat==='off'?'':'on',18)}</div>`
}
export function renderPlayer(m){
  const t=m.current
  $('footer').innerHTML=`<div class="song"><button data-act="page" data-val="player">${cover(t)}${nameplate(t)}</button>${like(m,t.id)}</div>
    <div class="control">${controls(m)}${seek(m)}</div>
    <div class="end">${ib('page','Lyrics','MicVocal','lyrics',m.page==='lyrics'?'on':'',18)}
    ${ib('page','Play queue','ListMusic','queue',m.page==='queue'?'on':'',20)}
    ${ib('mute',m.settings.volume?'Mute':'Unmute',m.settings.volume?'Volume2':'VolumeX')}
    ${range('volume',m.settings.volume,0,1,.01,'Volume')}
    ${ib('page','Now playing','Maximize2','player','',17)}</div>`
}
function cards(m,ids,slot){
  m.lists[slot]=ids
  return `<div class="cards">${ids.map((id,i)=>{
    const t=m.get(id)
    return `<button class="card" data-act="track" data-val="${slot}:${i}" aria-label="Play ${e(t.title)}">
    <span class="square">${cover(t)}<span class="hoverplay">${I(m.playing&&m.current.id===id?'Pause':'Play',18)}</span></span>${nameplate(t)}</button>`
  }).join('')}</div>`
}
export function empty(icon,title,body,button=''){
  return `<div class="empty">${I(icon,34)}<h3>${e(title)}</h3><p>${e(body)}</p>${button}</div>`
}
const addMusic=b('importMenu','Add music','Plus','pill primary')
function rows(m,ids,slot='main',limit=m.limit){
  m.lists[slot]=ids
  const queue=slot==='queue'
  const start=queue&&!m.settings.queueHistory?Math.max(0,m.state.index):0
  const size=Math.min(start+limit,ids.length)
  return `<div class="rows">${ids.slice(start,size).map((id,offset)=>{
    const i=start+offset
    const t=m.get(id)
    const active=queue?m.state.index===i:m.current.id===id&&m.playing
    return `<div class="track ${active?'current':''} ${queue?'queueRow':''}" ${queue?'draggable="true" data-qi="'+i+'"':''}>
    <button data-act="${queue?'select':'track'}" data-val="${queue?i:slot+':'+i}" class="lead">
      <span class="num">${active?I('AudioLines',19):queue?I('GripVertical',17):String(i+1).padStart(2,'0')}</span>
      ${cover(t)}${m.page==='search'?`<span class="caption"><strong>${e(t.title)}</strong><small><b class="origin ${t.remote?'stream':''}">${t.remote?(t.publicDomain?'Online · Commons':t.provider==='jellyfin'?'Online · Jellyfin':t.provider==='emby'?'Online · Emby':'Online'):'Offline'}</b> ${e(t.artist)}</small></span>`:nameplate(t)}</button>
    ${queue?`<div class="queueBtns">${i?ib('up','Move up','ChevronUp',i):''}${i+1<ids.length?ib('down','Move down','ChevronDown',i):''}${ib('remove','Remove','X',i)}</div>`:`<button class="album" data-act="album" data-val="${e(t.album)}">${e(t.album)}</button>${like(m,id)}`}
    <time>${t.duration?clock(t.duration):'—'}</time>
    ${ib('menu','Track options','Ellipsis',slot+':'+i)}
    </div>`
  }).join('')}</div>${size<ids.length?b('more','Show more','ChevronDown','pill soft'):''}`
}
function hero(m){
  const a=mixes[m.mix]
  m.lists.mix=a.ids
  return `<section class="hero slide${m.mix}" style="background-image:linear-gradient(90deg,rgba(12,5,26,.68),transparent 82%),url('${a.art}')">
    <div class="feature">${I('AudioLines',19)} Featured mix</div><h1>${a.name}</h1><p>${a.description}</p>
    <div class="actions">${b('track','Play mix','Play','pill mainplay','mix:0',17)}${ib('saveMix','Save as playlist','Plus','','glass',21)}${b('page','Search','Search','pill glass','search',17)}</div>
    <div class="dots">${mixes.map((a,i)=>ib('slide',a.name,'Equal',i,i===m.mix?'selected':'')).join('')}</div>
  </section>`
}
const allBtn=(target='library',name='View all')=>b('page',name,'ChevronRight','textbtn',target,17)
function chartShelf(m){
  const shelf=m.releases
  const region=m.settings.market.toUpperCase()
  const heading=band('Recent chart releases',ib('netChartRefresh','Refresh releases','RefreshCw','','round'))
  const status=shelf?.loading?'Refreshing…':shelf?.error?(shelf.time?'Saved results · ':'')+shelf.error:''
  const updated=shelf?.time?' · '+new Date(shelf.time).toLocaleString(undefined,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'}):''
  const cards=(shelf?.items||[]).map(t=>{
    const date=new Date(t.released+'T00:00:00Z').toLocaleDateString(undefined,{timeZone:'UTC',day:'numeric',month:'short',year:'numeric'})
    return `<button class="releaseTile" data-act="netRelease" data-val="${e(t.key)}" aria-label="Details for ${e(t.title)}"><i>${I('Disc3',23)}</i><span class="caption"><small>${e(date)}</small><strong>${e(t.title)}</strong><small>${e(t.artist)}</small></span></button>`
  }).join('')
  return `<section class="shelf newMusic">${heading}<p class="sub" role="status">Apple Music · ${e(region+updated)}${status?' · '+e(status):''}</p><div class="releaseRail">${cards}</div></section>`
}
function cardKey(m,row){
  const id=row.provider+':'+row.kind+':'+row.key
  m.cards.set(id,row)
  return e(id)
}
function newAlbums(m){
  const data=m.fresh
  const rows=data?.items||[]
  const state=data?.error?'Releases unavailable. Your library is still here.':data?.stale?'Saved releases · Offline':data?.loading?'Refreshing…':'YouTube Music · '+m.settings.market.toUpperCase()
  return `<section class="shelf arrivals">${band('New releases',ib('mixReload','Refresh discovery','RefreshCw','','round'))}<p class="sub">${e(state)}</p><div class="releaseRail">${rows.map(t=>`<button class="releaseTile" data-act="mixOpen" data-val="${cardKey(m,t)}"><i>${I('Disc3',23)}</i><span class="caption"><small>${e(t.tag)}</small><strong>${e(t.title)}</strong><small>${e(t.artist)}</small></span></button>`).join('')}</div></section>`
}
function trending(m){
  const lists=m.publicLists||defaultsLists.map(([key,title])=>({key,title,kind:'playlist',provider:'spotify'}))
  return `<section class="shelf">${band('Spotify picks',b('listSetup','Edit','PenLine','textbtn'))}<div class="topLists">${lists.map((row,i)=>`<button data-act="mixOpen" data-val="${cardKey(m,row)}"><i>${I(i===2?'Sparkles':'ChartNoAxesColumn',25)}</i><span class="caption"><strong>${e(row.title)}</strong><small>${row.failed?'Tap to retry':row.count?countTracks(row.count)+(row.stale?' · Saved':''):'Public playlist'}</small></span>${I('ChevronRight',17)}</button>`).join('')}</div></section>`
}
const countTracks=n=>n+' track'+(n===1?'':'s')
function metadataRows(m,entries){
  const find=matcher(m.tracks)
  return entries.map(row=>{
    const song=['song','video'].includes(row.kind),copy=song&&(row.provider==='commons'&&row.publicDomain||find(row))
    const details=[row.tag||({song:'Song',album:'Album',artist:'Artist',playlist:'Playlist'})[row.kind],row.year,row.artist!==row.title&&row.artist,publicNames[row.provider]].filter(Boolean).join(' · ')
    const icon=copy?'Play':song?'Plus':row.kind==='artist'?'UserRound':row.kind==='playlist'?'ListMusic':'Disc3'
    return `<button class="netrow collectionRow mixRow ${copy?'hasCopy':''}" data-act="mixOpen" data-val="${cardKey(m,row)}"><i>${I(icon,18)}</i><span class="caption"><strong>${e(row.title)}</strong><small>${e(details)}</small></span><span class="availability">${copy?'Play':song?'Add copy':I('ChevronRight',16)}</span></button>`
  }).join('')
}
function publicCollection(m){
  const d=m.detail,find=matcher(m.tracks)
  const ids=d.results.map(find).filter(Boolean).map(t=>t.id)
  m.lists.matched=ids
  const status=d.loading?'Loading…':d.error||[publicNames[d.entry.provider],countTracks(d.results.length),ids.length+' playable',d.stale?'Saved list':''].filter(Boolean).join(' · ')
  return heading(d.name,ib('back','Back','ArrowLeft','','round'))+
    '<div class="actions">'+(ids.length?b('mixPlay','Play available','Play','pill primary')+b('mixSave','Save matches','Plus','pill soft'):'')+
    b('mixCollection','Refresh','RefreshCw','pill soft')+'</div><p class="netnotice">'+e(status)+'</p>'+
    (d.results.length>ids.length?'<p class="netnotice">Add a copy to play tracks missing from your library.</p>':'')+metadataRows(m,d.results)
}
function combinedSearch(m){
  const scope=m.scope||'all',q=m.query.trim(),state=m.blend?.q===q?m.blend:null
  const banner=heading('Search',ib('page','Connect devices','Users','room','round')+ib('netSources','Music sources','Library','','round'))+
    chips('mixScope',[['all','All'],['device','On device'],['playlist','Playlists'],['song','Songs'],['album','Albums & films'],['artist','Artists']],scope)
  const playlists=m.state.playlists.filter(t=>norm(t.name).includes(norm(q)))
  const mine=['all','playlist'].includes(scope)&&playlists.length?section('Your playlists',playlists.map(t=>b('page',t.name+' · My library','ListMusic','navlink',t.id)).join('')):''
  const local=songIndex(m.tracks)(q,scope==='device'?'device':'all')
  const show=['all','song','device'].includes(scope)
  const ids=show?local.map(x=>x.id):[]
  const groups=new Map()
  if(['artist','album'].includes(scope)){
    for(const t of local){
      const value=t[scope]
      if(value&&norm(value).includes(norm(q)))groups.set(value,true)
    }
  }
  const grouped=groups.size?section('In your library',[...groups.keys()].slice(0,16).map(name=>b(scope,name,scope==='artist'?'UserRound':'Disc3','navlink',name)).join('')):''
  if(!q)return banner+(m.settings.searches.length?section('Recent searches',chips('query',m.settings.searches.map(x=>[x,x]),'')):'')+
    (m.settings.autoSearch&&scope!=='device'?'<p class="netnotice">Typing also searches enabled music services. Choose On device to stay local.</p>':'')+mine+grouped+
    (scope==='playlist'&&m.settings.spotifyPublic?trending(m):'')+
    (show?section('Ready to play',rows(m,ids)):m.settings.ytGuest&&scope==='album'?newAlbums(m):'')
  const p=state?.pages||{}
  const list=mixRows([p.lists,p.yt,p.top,p.apple,p.spotify,p.youtube],scope,m.settings.musicOnly)
  const hitLimit=scope==='all'&&list.length&&m.limit===100?6:m.limit
  const hits=ids.length?section('Ready to play',rows(m,ids, 'main',hitLimit)):''
  const errors=state?.errors.filter(x=>x!=='Wikimedia Commons'||(!list.length&&!hits&&!mine&&!p.archive?.length))||[]
  const status=scope==='device'?'Offline · Local results only':state?.loading?'Checking music services…':errors.length?'Unavailable · '+errors.join(', '):state?.stale?'Showing saved results':!m.settings.autoSearch&&!list.length&&scope!=='device'?'Press Enter to search music services.':''
  const archive=p.archive?.length?section('Playable archive',metadataRows(m,p.archive)):''
  const controls='<div class="actions searchStatus" role="status"><span>'+e(status)+'</span>'+(scope!=='device'?b('mixRetry',errors.length?'Retry':'Search now','RefreshCw','textbtn'):'')+'</div>'
  const online=list.length?section('Music catalog',metadataRows(m,list.slice(0,m.limit))+(list.length>m.limit?b('mixMore','Show more','ChevronDown','pill soft'):'')):''
  return banner+controls+hits+mine+archive+grouped+online+(!archive&&!state?.loading&&!hits&&!mine&&!grouped&&!online?empty('SearchX','No matches','Try a different name, check your sources or add your music.',addMusic):'')
}
function stations(m){
  const tiles=shelves.map(([key,name,desc,icon],index)=>{
    const ids=station(m,key)
    if(!ids.length)return ''
    m.lists[key]=ids
    return `<div class="station s${index}"><button data-act="station" data-val="${key}"><i>${I(icon,22)}</i><strong>${name}</strong><small>${desc}</small></button>${ib('track','Play '+name,'Play',key+':0','round',16)}</div>`
  }).join('')
  return tiles?`<section class="shelf">${band('Made for you','<div class="actions">'+ib('netCurate','AI music discovery','Sparkles','','round')+ib('refreshMix','Refresh mixes','RefreshCw','','round')+'</div>')}<div class="stations">${tiles}</div></section>`:''
}
function home(m){
  const mine=m.tracks.filter(t=>!t.demo&&!t.publicDomain).reverse().map(t=>t.id)
  const picks=m.settings.smartMix?personalMix(m.tracks,m.state,new Date().toISOString().slice(0,10),6):[...new Set([...mine.slice(0,3),...m.tracks.map(t=>t.id)])].slice(0,6)
  const recent=[...new Set(m.state.history)].slice(0,8)
  const p=m.settings
  const showRecent=p.recent&&recent.length
  return (p.featured?hero(m):'')+(p.moods?chips('mood',Object.keys(moods).map(name=>[name,name]),''):'')+(p.quick?`<section class="shelf">${band(p.smartMix?'Your smart mix':'Quick picks',allBtn())}${cards(m,picks,'quick')}</section>`:'')+
    (p.ytGuest?newAlbums(m):'')+
    (p.spotifyPublic?trending(m):'')+
    (p.daily?stations(m):'')+
    (p.chartShelf&&p.appleGuest?chartShelf(m):'')+
    (p.onlineShelf?`<section class="shelf">${band('Stream in Nova',b('allStreams','Browse all','ChevronRight','textbtn','',17))}${cards(m,recordings.slice(6,12).map(t=>t.id),'radio')}</section>`:'')+
    (showRecent||p.daily?`<section class="shelf">${band(showRecent?'Recently played':'Your daily mix',allBtn(showRecent?'history':'explore'))}${rows(m,showRecent?recent:m.picks.slice(0,6))}</section>`:'')||
    empty('House','Home is clear','Choose what appears here in Settings.',b('page','Settings','Settings','pill primary','settings')) 
}
function groups(m,key){
  const groups=new Map()
  for(const t of m.tracks){
    const name=t[key]||'Other'
    if(!groups.has(name))groups.set(name,[])
    groups.get(name).push(t)
  }
  return `<div class="groups">${Array.from(groups,([name,ts])=>`<button class="group" data-act="${key}" data-val="${e(name)}">${cover(ts[0])}<span class="caption"><strong>${e(name)}</strong><small>${count(ts)}</small></span></button>`).join('')}</div>`
}
const chips=(action,options,selected)=>`<div class="chips">${options.map(([key,label])=>b(action,label,'','pill '+(selected===key?'active':'soft'),key)).join('')}</div>`
const heading=(name,end='')=>`<div class="heading"><h1>${e(name)}</h1><div class="actions">${end}</div></div>`
const playBtns=slot=>b('track','Play','Play','pill primary',slot+':0',16)+ib('random','Shuffle play','Shuffle',slot,'round',18)
function library(m){
  const own=m.tracks.filter(t=>!t.publicDomain)
  const play=m.tab==='tracks'&&own.length
  let body
  switch(m.tab){
    case 'playlists':body=`<div class="groups">${b('create','New playlist','Plus','group')}${m.state.playlists.map(l=>`<button class="group" data-act="page" data-val="${l.id}">${cover(m.get(l.tracks[0]))}<span class="caption"><strong>${e(l.name)}</strong><small>${count(l.tracks)}</small></span></button>`).join('')}</div>`;break
    case 'local':{
      const local=m.tracks.filter(t=>!t.demo&&!t.remote).map(t=>t.id)
      body=local.length?rows(m,local):empty('FileMusic','Your music, here','Choose files on this device to get started.',addMusic);break
    }
    case 'tracks':body=rows(m,ordered(own,m.settings.sort,m.state.counts).map(t=>t.id));break
    default:body=groups({tracks:own},m.tab)
  }
  return heading('Your library',(play?playBtns('main'):'')+ib('importMenu','Add music','Plus','','round'))+
    chips('tab',[['tracks','Songs'],['album','Albums'],['artist','Artists'],['playlists','Playlists'],['local','Local files']],m.tab)+body
}
function detail(m){
  let {state:s,page}=m, l=s.playlists.find(p=>p.id===page)
  let [title,ids,desc]=l?[l.name,l.tracks,'Add songs from the track options menu.']:({
    liked:['Liked songs',s.likes,'Tap the heart on a track to save it here.'],
    downloads:['Downloads',m.tracks.filter(t=>t.downloaded).map(t=>t.id),'Save a direct audio link for offline playback.'],
    history:['History',s.history,'Play a song to start your history.'],
    queue:['Play queue',s.queue.map(o=>o.id),'Choose a song to start your queue.'],
    detail:[m.detail?.name,m.detail?.ids||[],'No matching songs.']
  })[page]||['Songs',[], 'Choose music from your library.']
  ids=ids.filter(id=>m.get(id))
  const queue=page==='queue'
  let tools=''
  if(!queue&&ids.length){
    const query=m.detailQuery||''
    tools='<div class="netfilter"><label class="search">'+I('Search',16)+'<input type="search" id="detailQuery" aria-label="Filter tracks" placeholder="Filter tracks" value="'+e(query)+'"></label>'+b('detailFind','Filter','Search','pill soft')+(query?ib('detailClear','Clear filter','X'):'')+'</div>'
    if(!l)tools+=chips('detailSort',[['added','Default'],['title','Title'],['artist','Artist'],['plays','Most played']],m.detailOrder||'added')
    const tracks=ids.map(id=>m.get(id))
    const matches=query?songIndex(tracks)(query):tracks
    ids=ordered(matches,m.detailOrder,m.state.counts).map(t=>t.id)
  }
  let header=heading(title,queue?((m.canUndo?ib('undo','Undo','Undo2','','round'):'')+b('clear','Keep current','','pill soft')):(ids.length?playBtns('main'):'')+(l?ib('edit','Edit playlist','Ellipsis','','round'):''))
  if(!queue&&ids.some(id=>downloadable(m.get(id))))tools+='<div class="actions">'+b('netSaveList','Save online tracks','Download','pill soft')+'</div>'
  if(page==='detail'&&m.detail?.station&&ids.length)tools+='<div class="actions">'+b('keepStation','Save as playlist','ListPlus','pill soft')+'</div>'
  if(page==='history')header+=`<div class="actions">${b('page','Listening stats','ChartNoAxesColumn','pill soft','stats')}${ids.length?b('clearHistory','Clear history','Trash2','pill soft'):''}</div>`
  if(m.detailQuery&&!ids.length)return header+tools+empty('SearchX','No matches','Try a different title or artist.')
  if(!ids.length)return header+empty('ListMusic','Nothing here yet',desc,page==='downloads'?b('link','Add link','Link2','pill primary'):b('page','Browse music','Library','pill primary','library'))
  return header+tools+`<div class="sub">${count(ids)}${m.settings.totalTime?' · '+clock(ids.reduce((sum,id)=>sum+m.get(id).duration,0)):''}${queue?' · Track '+(s.index+1)+' selected':''}</div>`+rows(m,ids,queue?'queue':'main')
}
function player(m){
  const t=m.current
  const focus=`<div class="albumFocus">${cover(t)}<div class="band"><div><h2>${e(t.title)}</h2><button class="artist" data-act="artist" data-val="${e(t.artist)}">${e(t.artist)}</button></div>${like(m,t.id)}</div>${m.settings.showFormat?'<div class="nowFormat">'+e([t.format||'Audio',m.status.rate?m.status.rate+' Hz':'',m.status.channels?m.status.channels+' ch':''].filter(Boolean).join(' · '))+'</div>':''}${m.page==='player'&&m.settings.previewLyrics&&t.lyrics?'<button dir="auto" id="lyricPreview" data-act="page" data-val="lyrics">Open lyrics</button>':''}${seek(m)}${controls(m)}</div>`
  const lyric=m.page==='lyrics'
  let content=lyric?(m.lines.length?`<div class="lyrics ${m.settings.lyricsSync&&m.lines[0]?.timed?'timed':''}">${m.lines.map((l,i)=>`<button dir="auto" data-act="line" data-val="${i}" class="line">${l.words.length?l.words.map(w=>`<span data-ms="${w.ms}">${e(w.text)}</span>`).join(''):e(l.text||'♪')}${l.background?'<small>'+e(l.background.text)+'</small>':''}${m.translated?.[i]?.main?`<small class="translated" dir="auto">${e(m.translated[i].main)}</small>`:''}${m.translated?.[i]?.background?`<small dir="auto">${e(m.translated[i].background)}</small>`:''}</button>`).join('')}</div>`:empty('MicVocal',t.demo?'Instrumental':m.searchingLyrics===t?'Finding lyrics…':'No lyrics attached','Import timed lyrics or send the title and artist to LRCLIB.',b('lyrics','Open lyrics','Folder','pill soft')+(!t.demo&&m.searchingLyrics!==t?b('findLyrics','Find on LRCLIB','Search','pill primary'):''))):
  `<div class="facts">${band('Track details',ib('currentMenu','Track options','Ellipsis'))}
    ${[['Album',t.album],['Genre',t.genre||'—'],['Source',t.provider|| (t.demo?'Nova Sessions':t.publicDomain?'Commons · Public domain':t.remote?'HTTPS':t.downloaded?'Download':'Local file')],['Format',t.format||'Auto'],['Decoder',m.status.rate?m.status.rate+' Hz · '+m.status.channels+' ch':'System player'],['Codec',m.status.decoder||t.format||'Unknown'],['Bit depth',m.status.depth?m.status.depth+' bit':'Unknown'],['Avg. bitrate',m.status.bitrate?Math.round(m.status.bitrate/1000)+' kbps':'Unknown'],['Processing',android?'Media3':'32-bit float · Stereo'],['Physical endpoint','Unverified'],['Output',m.status.outputRate?m.status.outputRate+' Hz · Shared':'System default']].map(([k,v])=>`<div class="setting">${k}<span>${e(v)}</span></div>`).join('')}
  <div class="actions">${b('currentRadio','Song radio','Radio','pill soft')}${b('page','Sound','SlidersVertical','pill soft','sound')}${b('timer',m.status.timer?'Timer on':'Sleep timer','Timer','pill soft')}</div></div>`
  return `${m.settings.playerStyle==='artwork'&&t.art?'<div class="nowBackdrop">'+cover(t)+'</div>':''}<div class="playerHead">${ib('back','Back','ChevronDown')}<strong>${lyric?(t.lyricSource==='LRCLIB'?'Lyrics · LRCLIB':'Lyrics'):'Now playing'}</strong><div class="actions">${m.settings.showRoom?ib('page','Listen together','Users','room'):''}${ib('currentMenu','Track options','Ellipsis','','smallOnly')}${ib('page','Queue','ListMusic','queue')}</div></div>
  <div class="full">${focus}<section class="right">${content}</section></div>
  <div class="actions centered">${b('page',lyric?'Now playing':'Lyrics',lyric?'Disc3':'MicVocal','pill soft',lyric?'player':'lyrics')}${lyric&&m.lines.length?b('translate',m.translating?'Cancel':m.translated?'Original':'Translate','AudioLines','pill soft')+ib('copyLyrics','Copy lyrics','Copy'):''}${lyric?b('lyrics','Import','Folder','pill soft'):''}${b('page','Queue','ListMusic','pill soft','queue')}${ib('page','Sound','SlidersVertical','sound','round smallOnly')}${ib('timer','Sleep timer','Timer','','round')}</div>`
}
function toggle(name,key,checked){
  return `<div class="setting">${e(name)}<button aria-label="${e(name)}" role="switch" aria-checked="${checked}" data-act="switch" data-val="${key}" class="switch"></button></div>`
}
function slider(k,label,value,min,max,step,suffix,display=value){
  return `<div class="setting">${label}${range(k,value,min,max,step,label)}<output data-out="${k}">${display}${suffix}</output></div>`
}
function sound(m){
  const p=m.settings
  const key=Object.keys(presets).find(k=>String(presets[k])===String(p.gains))
  return heading('Sound')+`<div class="settingsGrid"><section class="panel"><h2>Equalizer</h2>
  ${chips('preset',Object.keys(presets).map(k=>[k,k]),key)}
  ${p.gains.map((v,i)=>slider('eq'+i,['60 Hz','250 Hz','1 kHz','4 kHz','12 kHz'][i],v,-12,12,1,' dB')).join('')}
  <p>${android?'Frequencies follow your device’s equalizer.':'Five peak filters with a shared output limiter.'}</p>
  </section><section class="panel"><h2>Playback</h2>
  ${slider('volume','Volume',p.volume,0,1,.01,'%',Math.round(p.volume*100))}
  ${slider('speed','Speed',p.speed,.5,2,.05,'×')}
  ${android?'':slider('crossfade','Crossfade',p.crossfade,0,12,1,' s')+toggle('AutoMix · beta','automix',p.automix)+(p.automix?'<p>Align beats at similar tempos. Speed and pitch can shift by up to 5%. Other transitions use a regular crossfade. Set crossfade above zero to mix.</p>':'')+toggle('Wider stereo','spatial',p.spatial)}
  ${toggle('Skip long silences','skipSilence',p.skipSilence)}${toggle('Autoplay similar tracks','autoplay',p.autoplay)}
  <div class="setting">Sleep timer ${b('timer',m.status.timer===-1?'End of track':m.status.timer?clock(m.status.timer):'Off','Timer','pill soft')}</div>
  ${android?'':'<p>Changing speed also changes pitch.</p>'}</section></div>`
}
function settings(m){
  const p=m.settings
  const pick=(key,label)=>`<label class="setting">${label}<select aria-label="${label}" data-pref="${key}">${Object.entries(options[key]).map(([value,name])=>`<option value="${value}" ${value===p[key]?'selected':''}>${name}</option>`).join('')}</select></label>`
  const sw=(key,label)=>toggle(label,key,p[key])
  const choices=key=>Object.entries(options[key]).map(([value,name])=>
    `<button class="option ${value}" data-act="chooseLook" data-val="${key}:${value}" aria-pressed="${p[key]===value}">${key==='surface'?'<i><em></em></i>':''}${key==='accent'?'<i></i>':''}${name}${p[key]===value?I('Check',15):''}</button>`).join('')
  const panel=(title,icon,body)=>`<section class="panel pref"><h2>${I(icon,20)}${title}</h2>${body}</section>`
  const group=(key,title)=>`<div class="prefgroup ${key}" role="group" aria-label="${title}">${choices(key)}</div>`
  return heading('Settings',b('resetLook','Reset style','RefreshCw','pill outline'))+
  `<section class="panel look"><div class="band"><h2>Appearance</h2>${group('theme','Mode')}</div>
    ${group('surface','Surface style')}${group('accent','Accent color')}</section>
    <div class="settingsGrid">${panel('Interface','Settings2',pick('font','Font')+sw('compact','Compact song rows')+sw('motion','Motion')+
      (p.surface==='glass'?sw('softGlass','Reduce glass blur'):'')+pick('landing','Open Nova to'))}
    ${panel('Search and discovery','Search',sw('autoSearch','Search online as I type')+sw('ytGuest','YouTube Music')+sw('archiveSearch','Public-domain archive')+sw('spotifyPublic','Public Spotify playlists')+sw('appleGuest','iTunes and regional charts')+sw('smartMix','Personalized mix on this device')+b('listSetup','Edit Spotify picks','ListMusic','navlink')+b('netSources','Manage libraries','Library','navlink')+tab('Advanced provider tools','Settings2','online')+b('forgetServers','Forget server addresses','Trash2','navlink')+'<p>Search shares queries with enabled services and connected libraries. The archive can be temporarily unavailable. On device keeps queries local. Personalization learns from your plays, likes and dislikes on this device.</p>')}
    ${panel('Player','Disc3',pick('playerStyle','Artwork style')+sw('showFormat','Show audio format')+
      sw('fullBleed','Full-width artwork')+sw('showRoom','Listen Together shortcut')+(android?sw('hideStatus','Hide status bar in player'):sw('hideVolume','Hide volume slider')))}
    ${panel('Lyrics','MicVocal',pick('language','Translation language')+pick('lyricsSize','Text size')+pick('lyricsAlign','Alignment')+sw('previewLyrics','Preview in player')+sw('lyricsSync','Follow timed lyrics')+sw('lyricsBlur','Blur inactive lines')+sw('autoLyrics','Automatically find lyrics')+'<p>When enabled, Nova sends the title and artist of songs without lyrics to LRCLIB. Local lyrics take priority.</p>'+sw('cacheLyrics','Keep translated lyrics offline')+(p.cacheLyrics?b('clearTranslations','Clear saved translations','Trash2','navlink'):'')+
      '<div class="setting">Timing offset<div class="actions">'+ib('offset','Earlier by 100 ms','SkipBack','-100')+'<button data-act="offset" data-val="0" title="Reset timing">'+p.offset+' ms</button>'+ib('offset','Later by 100 ms','SkipForward','100')+'</div></div>')}
    ${panel('Home and library','Library',pick('sort','Song order')+sw('moods','Mood shortcuts')+sw('featured','Featured mix')+sw('quick','Quick picks')+sw('onlineShelf','Stream in Nova')+sw('chartShelf','Recent chart releases')+sw('recent','Recently played')+sw('daily','Daily mix')+sw('saveQueries','Remember local searches')+b('eraseQueries','Clear search history','Trash2','navlink'))}
    ${panel('Playback and sources','Headphones',tab('Sound and playback','SlidersVertical','sound')+sw('autoplay','Autoplay similar tracks')+
      (android?pick('wifiRate','Wi-Fi adaptive audio')+pick('cellRate','Mobile adaptive audio')+sw('wifiOnly','Download only on Wi-Fi')+sw('stopRemoved','Stop when app is dismissed'):'')+
      pick('market','Catalog region')+b('netSources','Music servers','Library','navlink')+b('netSettings','Music connections','Radio','navlink')+b('importMenu','Music sources','FolderPlus','navlink')+tab('Listening stats','ChartNoAxesColumn','stats'))}
    ${panel('Queue and discovery','ListMusic',sw('swipeNext','Swipe right to play next')+sw('queueHistory','Show previous tracks in queue')+sw('totalTime','Show total duration')+sw('freshPicks','Avoid recent suggestions')+sw('musicOnly','Prefer audio in YouTube search')+sw('timerFade','Fade before sleep timer'))}
    ${android?'':panel('Discord','Radio',b('discord',m.discord?'Disconnect Discord':'Connect desktop app','Radio','navlink')+'<p>Rich Presence shares your current song during this session.</p>')}
    ${panel('Last.fm','AudioLines',sw('lastNow','Share now playing')+sw('lastScrobble','Scrobble local music')+b('netSettings','Manage connections','Radio','navlink')+'<p>Sharing starts only when you connect Last.fm for this session.</p>')}
    ${panel('Niko Music','Folder',b('tasteFile','Import listening preferences','Headphones','navlink')+(p.nikoTaste?.length?b('forgetTaste','Remove imported artists ('+p.nikoTaste.length+')','Trash2','navlink'):'')+b('nikoImport','Import Niko settings','Folder','navlink')+(m.lastNiko?b('nikoUndo','Undo last import','RefreshCw','navlink'):'')+'<p>Review compatible settings from a Niko v1 JSON backup. Account data stays out of Nova.</p>')}
    ${panel('Profile','UserRound',input('name','Display name',p.name,'Your name','text','maxlength="32"')+b('name','Save name','Check','pill primary')+b('netUpdate','Check for updates','Download','navlink')+tab('Listen together','Users','room')+
      '<p>Nova 0.5.0 · '+(android?'Android':'Desktop')+'<br>Home checks enabled release feeds and Spotify lists. Disable automatic online search to submit searches manually. Streaming a built-in recording connects to Wikimedia Commons. Provider searches go to the selected service. Rooms share track details and playback timing. ListenBrainz sharing is optional.</p>')}
    </div>`
}

function room(m){
  const r=m.room
  const body=!r?`<div class="panel"><h2>Start a session</h2><p>No Google account needed. Use your Nova server to host or paste a room invitation below. Each device needs its own copy of the music.</p>
    ${input('server','Server address',m.server||'','https://your-server','url')}
    ${input('nickname','Display name',m.settings.name,'Your name','text','maxlength="32"')}
    ${b('host','Create room','Users','pill primary')}
    <div class="rule"></div>${input('code','Join with a code or invite link',m.inviteCode||'','Six characters or paste an invite','text','maxlength="2048"')}
    ${b('join','Join room','ArrowUpRight','pill soft')}</div>`:
    `<section class="panel room"><div class="feature">${m.connected?'Connected':'Connecting'}</div><h1>${e(r.code)}</h1><canvas id="qr"></canvas>
    ${b('copy','Copy invite','Copy','pill soft')}<p>Share this code only with people you want to join.</p></section>
    <section class="panel"><h2>Listeners · ${r.members.length} / ${r.maxMembers}</h2>
    ${r.members.map(mem=>`<div class="setting">${e(mem.displayName)} ${mem.isHost?'Host':m.you?.isHost?b('kick','Remove','','pill soft',mem.memberId):''}</div>`).join('')}
    ${m.you?.isHost?toggle('Host controls only','hostOnly',r.hostOnlyControl)+b('shareQueue','Share current queue','ListMusic','pill primary'):''}
    ${b('leave','Leave room','X','pill soft')}</section>`
  return heading('Listen together')+`<div class="settingsGrid">${body}</div>`
}
export function content(m) {
  m.lists={};m.cards=new Map()
  switch(m.page){
    case 'home':return home(m)
    case 'library':return library(m)
    case 'explore':return heading('Explore',b('netCharts','Top songs','ChartNoAxesColumn','pill primary'))+section('Browse by genre',groups(m,'genre'))+band('Your daily mix',playBtns('main'))+rows(m,m.picks)
    case 'more':return heading('More')+[['Explore','Compass','explore'],['History','History','history'],['Downloads','Download','downloads'],['Play queue','ListMusic','queue'],['Sound','SlidersVertical','sound'],['Listen together','Users','room'],['Statistics','ChartNoAxesColumn','stats'],['Settings','Settings','settings']].map(a=>tab(...a)).join('')
    case 'search':return combinedSearch(m)
    case 'collection':return publicCollection(m)
    case 'sound':return sound(m)
    case 'settings':return settings(m)
    case 'lyrics':case 'player':return player(m)
    case 'room':return room(m)
    case 'stats':{
      const ids=Object.keys(m.state.counts).sort((a,b)=>m.state.counts[b]-m.state.counts[a])
      const sum=obj=>Object.values(obj).reduce((s,n)=>s+n,0)
      const story=replay(m.year,m.years,m.byId)
      const years=Object.keys(m.years).sort().reverse()
      const recap=story?`<section class="recap"><div class="band"><strong>NOVA REPLAY · ${m.year}</strong>${ib('copyReplay','Copy summary','Copy')}</div>
        <h2>${e(story.span)}</h2><p>${e(story.top)}${story.song?' · '+e(story.song):''}</p>
        <div class="monthBars">${story.months.map((ms,i)=>`<span title="${Math.round(ms/60000)} min"><i style="height:${Math.ceil(ms/Math.max(...story.months,1)*80)}%"></i>${'JFMAMJJASOND'[i]}</span>`).join('')}</div>
        ${story.ids.length?b('track','Play my Replay','Play','pill primary','replay:0'):''}</section>`:''
      m.lists.replay=story?.ids||[]
      return heading('Listening stats')+(years.length>1?chips('replayYear',years.map(y=>[y,y]),String(m.year)):'')+recap+`<div class="stats">${[[sum(m.state.counts),'Plays'],[clock(sum(m.state.listenedMs)/1000),'Time · min:sec'],[ids.length,'Unique tracks']].map(([n,label])=>'<div class="panel"><h2>'+n+'</h2><small>'+label+'</small></div>').join('')}</div>`+
      ['artist','album'].map(key=>{
        const ranked=rankings(m.tracks,m.state.counts,key)
        return ranked.length?section(key==='artist'?'Top artists':'Top albums','<div class="groups">'+ranked.map(([name,n])=>b(key,name+' · '+n,'AudioLines','group',name)).join('')+'</div>'):''
      }).join('')+
      (ids.length?section('Most played',rows(m,ids)):empty('Headphones','No plays yet','Your listening summary will appear here.'))
    }
    default:return detail(m)
  }
}
