import {createBlend,defaultsLists} from './blend.js'
import {spotifyPlaylist} from './niko.js'
import {matcher} from './matching.js'
import {colorFromCover} from './appearance.js'
import {station,shelves,importTaste} from './stations.js'
import {nikoPrefs,moodTracks} from './niko.js'
import {looks,options,applyLook} from './appearance.js'
import './appearance.css'
import '@fontsource-variable/manrope/index.css'
import './style.css'
import {android,native,engine} from './bridge.js'
import {demo,defaults,initialQueue,forEngine,cleanLink,publicTrack,match,timeLine,clock,esc,mixes,presets} from './model.js'
import {cover,renderShell,renderPlayer,content,$,btn as b,ib,input} from './views.js'
import {onlineController,onlineInput,onlineView} from './online.js'
import {portableState,recordTime,replay} from './listening.js'
import {translate,languages,cachedLyrics,keepLyrics} from './translation.js'
import {distinctTracks} from './library-tools.js'
import {recordings,offlineCopy,playableQueue} from './recordings.js'
import {Party,parseInvite} from './party.js'
import QRCode from 'qrcode'

const m={
  years:{},year:new Date().getFullYear(),tracks:demo.slice(),settings:{...defaults},state:initialQueue(),page:'home',tab:'tracks',field:'all',query:'',
  limit:100,back:[],forward:[],mix:0,lists:{},status:{},pos:0,playing:false,lines:[],
  get(id){return this.byId.get(id)},
  get current(){return this.get(this.state.queue[this.state.index]?.id)||this.tracks[0]},
  get duration(){return this.status.duration||this.current.duration},
  reindex(){this.byId=new Map(this.tracks.map(t=>[t.id,t]));this.visible=new Set(distinctTracks(this.tracks).map(t=>t.id));this.catalog=forEngine(this.tracks)}
}
const dialog=$('dialog')
document.addEventListener("error",e=>{if(e.target?.matches?.("img.cover"))e.target.outerHTML=cover(null)},true)
let toastTimer,saveTimer,searchTimer,change=0,scrollLine=-1,loaded=false,busy=false,started=false,dragSeek=false
let sequence=Promise.resolve(),lastSave=Promise.resolve()
function toast(s){
  $('#toast').textContent=s?.message||String(s)
  $('#toast').classList.add('visible')
  clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('#toast').classList.remove('visible'),3300)
}
function run(fn){return Promise.resolve().then(fn).catch(toast)}
function save(){
  clearTimeout(saveTimer)
  const data=JSON.stringify({years:m.years,state:portableState(m.state,m.tracks),tracks:m.tracks.filter(t=>!t.remote),settings:m.settings,position:m.current.remote?0:m.pos})
  lastSave=lastSave.then(()=>native('save',{data})).catch(toast)
  return lastSave
}
function dirty(){clearTimeout(saveTimer);saveTimer=setTimeout(save,240)}
function apply(type='init',payload={}){
  const job=sequence.then(async()=>{
    const r=await engine({state:m.state,avoidRecent:m.settings.freshPicks,action:{type,...payload},tracks:m.catalog,query:m.query,field:m.field})
    Object.assign(m,{state:r.state,picks:r.picks,results:r.results.filter(id=>m.visible.has(id)),canUndo:r.canUndo})
    if(type!=='init')dirty()
    return r
  })
  sequence=job.catch(()=>{})
  return job
}
const systemTheme=matchMedia('(prefers-color-scheme: light)')
let systemBars=''
systemTheme.addEventListener('change',()=>{if(m.settings.theme==='system')theme()})
function theme(){
  const light=applyLook(m.settings,systemTheme.matches)
  colorFromCover(m.current,m.settings.accent==='art')
  const hidden=m.settings.hideStatus&&['player','lyrics'].includes(m.page)
  const signature=[light,hidden,m.settings.stopRemoved].join()
  if(android&&systemBars!==signature){
    systemBars=signature
    run(()=>native('systemBars',{light,hidden,stopRemoved:m.settings.stopRemoved}))
  }
}
function render(){
  theme();renderShell(m);renderPlayer(m)
  const draftName=$('#name')?.value
  const top=$('main').scrollTop
  $('main').innerHTML=m.page==='online'?onlineView(m):content(m)
  if($('#name')&&draftName!=null)$('#name').value=draftName
  const activeChip=$('.chips .active')
  if(activeChip) activeChip.parentElement.scrollLeft=Math.max(0,activeChip.offsetLeft-activeChip.parentElement.clientWidth/2)
  $('main').scrollTop=top
  document.body.classList.toggle('fullPage',['player','lyrics'].includes(m.page))
  if($('#qr')&&party.invite)QRCode.toCanvas($('#qr'),party.invite,{width:160,margin:2}).catch(toast)
  scrollLine=-1
  progress()
}
function progress(){
  if(!dragSeek){
    document.querySelectorAll('.pos').forEach(el=>el.textContent=clock(m.pos))
    document.querySelectorAll('.dur').forEach(el=>el.textContent=clock(m.duration))
    document.querySelectorAll('[data-range=seek]').forEach(el=>{el.max=m.duration||1;el.value=m.pos;paint(el)})
  }
  const preview=$('#lyricPreview')
  if(preview){
    const line=m.lines[0]?.timed&&m.settings.lyricsSync?Math.max(0,timeLine(m.lines,m.pos*1000-m.settings.offset)):0
    const label=m.lines[line]?.text||'Open lyrics'
    if(preview.textContent!==label)preview.textContent=label
  }
  if(m.page==='lyrics'&&m.settings.lyricsSync&&m.lines[0]?.timed){
    const n=timeLine(m.lines,m.pos*1000-m.settings.offset)
    if(scrollLine!==n){
      document.querySelectorAll('.line').forEach((el,i)=>el.classList.toggle('active',i===n))
      const el=$('.line.active')
      if(el){const root=$('.lyrics');root.scrollTo({top:el.offsetTop-root.clientHeight*.4,behavior:m.settings.motion?'smooth':'auto'})}
      scrollLine=n
    }
    paintWords(m.pos)
    m.lastLyricTick=performance.now()
  }
}
function paintWords(position){
  const words=document.querySelectorAll('.line.active [data-ms]')
  const ms=position*1000-m.settings.offset
  words.forEach((el,i)=>{
    const start=Number(el.dataset.ms)
    const end=Number(words[i+1]?.dataset.ms)||Math.min(m.lines[scrollLine+1]?.ms||Infinity,start+700)
    const fill=Math.max(0,Math.min(1,(ms-start)/Math.max(1,end-start)))
    el.style.setProperty('--word',Math.round(fill*100)+'%')
    el.classList.toggle('sung',start<=ms)
  })
}
function lyricFrame(){
  if(m.page==='lyrics'&&m.playing&&m.settings.motion&&m.settings.lyricsSync&&m.lastLyricTick){
    paintWords(m.pos+Math.min(0.4,(performance.now()-m.lastLyricTick)/1000)*(m.room?1:m.settings.speed))
  }
}
setInterval(lyricFrame,40)
let translationId=0
const translations=new Map()
function stopTranslation(){translationId++;m.translated=null;m.translating=false}
async function translateLyrics(){
  const url=$('#translator').value.trim(),target=m.settings.language
  const track=m.current,lines=m.lines
  const key=JSON.stringify([url,track.id,target,track.lyrics])
  const ticket=++translationId
  const active=()=>ticket===translationId&&m.current===track&&m.page==='lyrics'
  m.translating=true;render()
  try{
    const output=translations.get(key)||await translate(lines,async text=>{
      const response=await native('online',{method:'translate',url,target,lines:text})
      return response.lines
    },active)
    if(!active()||!output)return
    translations.delete(key);translations.set(key,output)
    if(translations.size>12)translations.delete(translations.keys().next().value)
    if(output.every((x,i)=>!x.main||x.main===lines[i].text))return toast('No translation changes')
    if(m.settings.cacheLyrics&&!keepLyrics(track,target,output))toast('Translation available for this session only')
    m.translated=output
  }finally{if(ticket===translationId){m.translating=false;render()}}
}
const lyricRequests=new WeakMap()
function requestLyrics(t,manual=false){
  if(t.demo||t.lyrics||!t.artist||!t.title){if(manual)toast('A title and artist are required.');return}
  if(!manual&&!m.settings.autoLyrics)return
  const previous=lyricRequests.get(t)
  if(previous?.loading||(!manual&&previous?.time>Date.now()-600000))return
  const job={loading:true,time:Date.now()}
  lyricRequests.set(t,job)
  m.searchingLyrics=t
  run(async()=>{
    try{
      const found=await native('online',{method:'lookupLyrics',title:t.title,artist:t.artist,duration:t.duration})
      if(t.lyrics||(!manual&&!m.settings.autoLyrics))return
      if(!found.lyrics){if(t===m.current&&m.page==='lyrics')toast('No exact lyric match on LRCLIB');return}
      const parsed=await engine({action:{type:'lyrics',text:found.lyrics}})
      if(t.lyrics||!parsed.lines.length||(!manual&&!m.settings.autoLyrics))return
      t.lyrics=found.lyrics;t.lyricSource='LRCLIB'
      if(t===m.current){stopTranslation();m.lines=parsed.lines}
      dirty()
    }catch(e){if(t===m.current&&(manual||m.page==='lyrics'))toast(e)}
    finally{
      job.loading=false
      if(m.searchingLyrics===t)m.searchingLyrics=null
      if(t===m.current&&['lyrics','player'].includes(m.page))render()
    }
  })
}
async function lyricText(){
  stopTranslation()
  const t=m.current
  m.lines=[]
  if(t.lyrics){
    const r=await engine({action:{type:'lyrics',text:t.lyrics}})
    if(t===m.current)m.lines=r.lines
  }else requestLyrics(t)
}
function snapshot(){return {page:m.page,detail:m.detail,tab:m.tab,scroll:$('main').scrollTop,query:m.query}}
function go(page,detail){
  if(page!==m.page||detail){m.back.push(snapshot());m.forward=[]}
  if(m.back.length>64)m.back.shift()
  openPage({page,detail})
}
function openPage({page,detail,scroll=0,tab,query}){
  if(page!=='search')blend.cancel()
  if(page!=='lyrics')stopTranslation()
  m.page=page;m.detail=detail;m.limit=100;m.detailQuery='';m.detailOrder='added'
  if(tab)m.tab=tab
  if(query!==undefined)m.query=query
  if(page==='lyrics'||(page==='player'&&m.settings.previewLyrics))run(async()=>{await lyricText();if(m.page==='lyrics')render();else progress()})
  if(page==='home')refreshHome()
  if(page==='search'){$('#search').value=m.query;search()}
  render();$('main').scrollTop=scroll
}
function back(forward=false){
  if(dialog.open){dialog.close();return true}
  const src=forward?m.forward:m.back
  if(src.length){(forward?m.back:m.forward).push(snapshot());openPage(src.pop());return true}
  return false
}
window.novaBack=()=>back()
function search(){
  blend.search()
  clearTimeout(searchTimer)
  searchTimer=setTimeout(()=>run(async()=>{await apply();if(m.page==='search')render()}),130)
}
function remember(){
  if(m.settings.saveQueries&&m.page==='search'&&m.query.trim()){
    m.settings.searches=[...new Set([m.query.trim(),...m.settings.searches])].slice(0,8)
    dirty()
  }
}
function tracksForNative(){
  return playableQueue(m.state.queue,m.tracks,m.byId).map(({id,src,duration,title,album,artist,art})=>{
    return {id,src,duration,title,artist,album,...(android?{art}:{})}
  })
}
async function loadQueue(position,playing){
  change++
  m.pos=position
  m.status={timer:m.status.timer}
  loaded=false
  await native('play',{tracks:tracksForNative(),index:Math.max(0,m.state.index),position,playing})
  loaded=m.state.index>=0;m.playing=loaded&&playing
  if(m.page==='lyrics'||(m.page==='player'&&m.settings.previewLyrics))await lyricText()
  dirty()
}
const party=new Party({
  onError:toast,
  onChange(room,you){
    if(!room&&m.room)run(preferences)
    m.room=room;m.you=you;m.connected=party.connected
    if(m.page==='room')render()
    else renderShell(m)
  },
  onPlayback:(track,ms,playing,queue,index)=>run(async()=>{
    m.roomPendingUntil=0
    const item=match(track,m.tracks)
    if(!item){await native('pause');toast('Add “'+track.title+'” to this device to listen.');return}
    const found=queue.map(t=>match(t,m.tracks)?.id)
    const ids=found.includes(undefined)||!found.length?[item.id]:found
    if(ids.length===1)index=0
    if(m.current.id!==item.id||m.state.index!==index||ids.join('|')!==m.state.queue.map(t=>t.id).join('|')){
      await apply('play',{ids,index});started=true
    }else if(playing&&!started){await apply('select',{index});started=true}
    await loadQueue(ms/1000,playing)
    render()
  })
})
function shareQueue(play=m.playing,position=m.pos){
  if(!m.state.queue.length)return toast('Choose a song first')
  const start=Math.max(0,m.state.index-12)
  const queue=m.state.queue.slice(start,start+26).map(t=>publicTrack(m.get(t.id)))
  if(party.connected)m.roomPendingUntil=performance.now()+1200
  party.command('setQueue',{queue,queueIndex:m.state.index-start,isPlaying:play,positionMs:Math.round(position*1000)})
}
function canControl(){
  if(m.room&&!party.connected){toast('Reconnecting to the room');return false}
  if(m.room?.hostOnlyControl&&!m.you?.isHost){toast('Only the host can change playback');return false}
  return true
}
async function transport(type,params={}){
  if(!canControl())return
  const s=m.state
  if(type==='prev'&&m.pos>3)return seek(0)
  if(type==='toggle'){
    if(m.room){
      if(!m.room.playback?.track)return shareQueue(true)
      return party.command(m.playing?'pause':'play',{positionMs:Math.round(m.pos*1000)})
    }
    if(!s.queue.length)return transport('play',{ids:m.tracks.filter(t=>!t.remote).map(t=>t.id),index:0})
    if(!started&&!m.playing){await apply('select',{index:s.index});started=true}
    change++
    if(!loaded||m.status.ended)await loadQueue(m.status.ended?0:m.pos,true)
    else{await native(m.playing?'pause':'resume');m.playing=!m.playing}
    render();dirty();return
  }
  if(type==='repeat'){
    if(m.room)return toast('Repeat is unavailable in a room')
    await apply(type);await native('repeat',{mode:m.state.repeat});render();return
  }
  remember()
  const before=s.queue[s.index]?.key
  const r=await apply(type,params)
  const start=['play','select','next','prev'].includes(type)
  const pos=start||before!==m.state.queue[m.state.index]?.key?0:m.pos
  if(r.stopped&&start){
    if(!params.ended)toast('End of queue')
    return
  }
  if(start)started=true
  if(m.room){shareQueue(start||m.playing,pos);render();return}
  await loadQueue(pos,start||m.playing)
  render()
}
async function seek(position){
  if(!canControl())return
  if(m.room)return party.command('seek',{positionMs:Math.round(position*1000)})
  change++
  if(!loaded)await loadQueue(position,false)
  else await native('seek',{position})
  m.pos=position;progress();dirty()
}
let lastPoll=0,listenMs=0,listenId=null
async function poll(){
  if(busy)return
  const token=change
  busy=true
  try{
    const data=await native('status')
    if(change!==token||data.index<0||(m.room&&performance.now()<m.roomPendingUntil))return
    const was=m.status,now=performance.now()
    if(data.error&&data.error!==was.error)toast(data.error)
    let redraw=m.playing!==data.playing||m.page==='player'&&data.rate!==was.rate
    const expected=m.get(m.state.queue[data.index]?.id)
    if(data.src&&expected?.src!==data.src&&
       !(expected?.remote&&m.tracks.some(t=>t.savedFrom===expected.id&&t.src===data.src))){
      const t=m.tracks.find(t=>t.src===data.src)
      if(!t)return
      await apply('play',{ids:[t.id],index:0})
      redraw=true;started=true
    }else if(data.index!==m.state.index&&m.state.queue[data.index]){
      await apply('select',{index:data.index})
      if(m.room&&m.you?.isHost)shareQueue(true,data.position)
      redraw=true;started=true
    }
    if(data.playing&&lastPoll&&m.current.id===listenId)listenMs+=Math.min(2000,now-lastPoll)
    if(listenId&&!m.get(listenId))listenMs=0
    if(listenId&&(listenMs>=10000||listenId!==m.current.id||!data.playing)&&listenMs>0){
      const ms=Math.round(listenMs);listenMs=0
      recordTime(m.years,listenId,ms)
      await apply('listen',{id:listenId,ms})
    }
    if(token!==change)return
    online.tick(data)
    updatePresence(data)
    if(data.playing&&m.settings.autoLyrics)requestLyrics(m.current)
    lastPoll=now;listenId=m.current.id
    m.status=data;m.pos=data.position;m.playing=data.playing;loaded=true
    if(redraw){if(m.page==='lyrics'||(m.page==='player'&&m.settings.previewLyrics))await lyricText();render()}
    else progress()
    if(data.ended&&!was.ended&&m.room&&m.you?.isHost)party.command('pause',{positionMs:Math.round(m.pos*1000)})
    if(data.ended&&!was.ended&&!m.room&&m.settings.autoplay)await transport('next',{ended:true,autoplay:true})
  }finally{busy=false}
}
function modal(title,body){
  dialog.innerHTML=`<div class="band"><h2>${esc(title)}</h2>${ib('close','Close','X')}</div>${body}`
  if(!dialog.open)dialog.showModal()
  dialog.querySelector('input')?.focus()
}
const item=(act,label,icon='',value='')=>b(act,label,icon,'navlink',value)
function menu(t,slot='',index=-1){
  m.chosen=t
  modal(t.title,item('startRadio','Start song radio','Radio')+item('enqueue','Play next','CornerDownRight','next')+item('enqueue','Add to queue','ListMusic')+item('addTo','Add to playlist','ListPlus')+
    item('dislike',m.state.dislikes.includes(t.id)?'Allow in discovery':'Hide from discovery','SkipForward',t.id)+
    item('artist','View artist','UserRound',t.artist)+item('album','View album','Disc3',t.album)+
    (t.remote&&t.canDownload!==false?item('saveRemote','Download','Download'):'')+
    (slot==='main'&&m.state.playlists.some(l=>l.id===m.page)?
    (index>0?item('earlier','Move up','ArrowUp',index):'')+
    (index+1<m.lists.main.length?item('later','Move down','ArrowDown',index):'')+
    item('drop','Remove from playlist','Trash2',index):'')+
    (!t.demo&&!t.publicDomain?item('forget','Remove from library','Trash2'):''))
}
function linkForm(url=''){
  modal('Stream audio',input('url','Direct HTTPS audio link',url,'https://…','url')+input('title','Track name','','Optional')+
  '<p>Play a public audio file for this session, or download up to 256 MiB for offline listening. Use links you have permission to play and save.</p><div class="actions">'+
  b('stream','Play','Play','pill primary')+b('download','Download','Download','pill soft')+'</div>')
}
async function mergeTracks(tracks){
  if(!tracks?.length)return
  const byId=new Map(m.byId)
  for(const t of tracks)byId.set(t.id,t)
  m.tracks=[...byId.values()];m.reindex()
  await apply();dirty()
}
async function addTracks(tracks,play=false){
  if(!tracks?.length)return
  await mergeTracks(tracks)
  if(play)await transport('play',{ids:tracks.map(t=>t.id),index:0})
  else{m.tab=tracks.some(t=>t.remote)?'tracks':'local';go('library');toast('Added '+tracks.length+' track'+(tracks.length===1?'':'s'))}
}
async function download(url,title,source){
  if(source&&m.tracks.some(t=>t.savedFrom===source.id))return go('downloads')
  toast('Downloading audio…')
  const t=await native('download',{url,title,wifiOnly:m.settings.wifiOnly})
  if(t){await addTracks([source?offlineCopy(t,source):t]);go('downloads');toast('Saved for offline listening')}
}
async function disconnectTracks(provider){
  const old=m.current.id,had=m.state.queue.some(t=>m.get(t.id)?.provider===provider)
  m.state=portableState(m.state,m.tracks)
  m.tracks=m.tracks.filter(t=>t.provider!==provider);m.reindex()
  await apply()
  if(had)await loadQueue(old===m.current.id?m.pos:0,old===m.current.id&&m.playing)
  if(m.page==='detail')m.detail.ids=m.detail.ids.filter(id=>m.get(id))
  render();dirty()
}
const online=onlineController({m,render,modal,go,toast,apply,addTracks,transport,mergeTracks,disconnectTracks})
const blend=createBlend({m,render,go,apply,toast,mergeTracks,transport,account:online.account,
  call:(method,params)=>native('online',{method,...params}),choose:row=>{
    m.selectedResult=row
    modal(row.title,'<p>'+esc(row.artist)+' · Catalog listing</p><p>No matching playable copy yet. Choose your file or connect a library.</p>'+
      item('copyForResult','Choose audio files','FileMusic')+item('scan','Scan music','Folder')+item('netSources','Music sources','Library'))
  }})
function refreshHome(){
  if(m.settings.appleGuest)run(()=>online.releases())
  blend.home()
}
let lastPresence
function updatePresence(data){
  if(!m.discord||android)return
  const t=m.current
  const speed=m.room?1:m.settings.speed
  const start=Math.round(Date.now()/1000-data.position/speed)
  const end=Math.round(start+data.duration/speed)
  const key=data.playing?t.id:null
  if(lastPresence?.key===key&&(!key||Math.abs(start-lastPresence.start)<3&&Math.abs(end-lastPresence.end)<3))return
  const sent=lastPresence={key,start,end}
  native('presence',key?{title:t.title,artist:t.artist,start,end}:{}).catch(e=>{
    if(lastPresence===sent){m.discord=false;lastPresence=null;toast(e);if(m.page==='settings')render()}
  })
}
async function action(act,v){
  const p=m.settings,s=m.state
  if(dialog.open&&act!=='close')dialog.close()
  if(act==='netFromSearch')remember()
  if(act.startsWith('net')){
    if(['netDisconnect','netServerOff'].includes(act))blend.reset()
    return online.action(act,v)
  }
  if(act.startsWith('mix'))return blend.action(act,v)
  const [slot,num]=v.split(':')
  const list=m.lists[slot]
  switch(act){
    case 'page':go(v);if(v==='search')$('#search')?.focus();return
    case 'allStreams':return go('detail',{name:'Stream in Nova',ids:recordings.map(t=>t.id)})
    case 'copyForResult':{
      const files=await native('import')
      if(!files?.length)return
      await mergeTracks(files)
      const t=matcher(files)(m.selectedResult)
      if(t)return transport('play',{ids:[t.id],index:0})
      toast('Files imported. Choose the recording to play.')
      return go('detail',{name:'Imported music',ids:files.map(t=>t.id)})
    }
    case 'listSetup':{
      const lists=p.spotifyLists||defaultsLists
      return modal('Spotify picks','<p>Paste public playlist links or IDs. Nova refreshes track listings on Home.</p>'+lists.map(([id],i)=>input('list'+i,'Playlist '+(i+1),'https://open.spotify.com/playlist/'+id)).join('')+b('saveLists','Save','Check','pill primary')+b('resetLists','Restore defaults','RefreshCw','pill soft'))
    }
    case 'resetLists':delete p.spotifyLists;blend.reset();toast('Default playlists restored');break
    case 'saveLists':{
      const next=defaultsLists.map((_,i)=>[spotifyPlaylist($('#list'+i).value),'Playlist '+(i+1)])
      if(new Set(next.map(row=>row[0])).size!==next.length)throw Error('Choose three different playlists')
      p.spotifyLists=next;blend.reset();toast('Playlists updated');break
    }
    case 'forgetServers':delete p.addresses;toast('Saved server addresses cleared');break
    case 'back':if(!back())go('home');return
    case 'forward':return back(true)
    case 'close':return dialog.close()
    case 'refreshMix':m.rotation=(m.rotation||0)+1;break
    case 'station':return go('detail',{name:v==='quick'?'Top picks':shelves.find(a=>a[0]===v)[1],ids:v==='quick'?m.picks:list,station:true})
    case 'keepStation':await apply('create',{name:m.detail.name,ids:m.lists.main});toast('Saved to playlists');break
    case 'currentRadio':case 'startRadio':{
      const t=act==='currentRadio'?m.current:m.chosen
      const ids=station(m,'radio',t)
      if(!ids.length)return toast('No other eligible tracks. Add music or adjust discovery settings.')
      if(!canControl())return
      const radio=[t.id,...ids]
      await transport('play',{ids:radio,index:0})
      return go('detail',{name:t.title+' radio',ids:radio,station:true})
    }
    case 'slide':m.mix=+v;break
    case 'saveMix':await apply('create',{name:mixes[m.mix].name,ids:mixes[m.mix].ids});toast('Saved to playlists');break
    case 'more':m.limit+=100;break
    case 'artist':case 'album':case 'genre':return go('detail',{name:v,ids:m.tracks.filter(t=>(t[act]||'Other')===v).map(t=>t.id)})
    case 'tab':m.tab=v;m.limit=100;break
    case 'query':m.query=v;$('#search').value=v;blend.search();await apply();break
    case 'track':
      if((slot==='quick'||slot==='radio')&&m.playing&&list[+num]===m.current.id)return transport('toggle')
      return transport('play',{ids:list,index:+num})
    case 'random':return transport('play',{ids:list,shuffle:true})
    case 'select':case 'remove':return transport(act,{index:+v})
    case 'up':case 'down':return transport('move',{from:+v,to:+v+(act==='up'?-1:1)})
    case 'next':case 'prev':case 'toggle':case 'repeat':case 'shuffle':case 'clear':case 'undo':return transport(act)
    case 'dislike':await apply('dislike',{id:v});toast(m.state.dislikes.includes(v)?'Hidden from discovery':'Restored to discovery');break
    case 'detailSort':m.detailOrder=v;m.limit=100;break
    case 'detailFind':m.detailQuery=$('#detailQuery').value;m.limit=100;break
    case 'detailClear':m.detailQuery='';m.limit=100;break
    case 'like':await apply('like',{id:v});break
    case 'mute':if(p.volume)m.prevVolume=p.volume;await setting('volume',p.volume?0:m.prevVolume||.65);break
    case 'name':p.name=$('#name').value.trim();toast('Name saved');break
    case 'chooseLook':if(options[slot]&&Object.prototype.hasOwnProperty.call(options[slot],num))p[slot]=num;break
    case 'offset':p.offset=+v?Math.max(-5000,Math.min(5000,p.offset+(+v))):0;break
    case 'resetLook':Object.assign(p,looks);toast('Nova style restored');break
    case 'eraseQueries':p.searches=[];toast('Search history cleared');break
    case 'mood':return go('detail',{name:v,ids:moodTracks(distinctTracks(m.tracks),v,s.dislikes)})
    case 'discord':{
      if(m.discord){
        lastPresence=null;m.discord=false
        await native('presence',{disconnect:true});break
      }
      return modal('Discord Rich Presence','<p>Share the playing title, artist and playback progress with the local Discord desktop app until Nova closes. Use your Discord application ID. No token is needed.</p>'+input('discordId','Application ID','','Numeric ID')+b('connectDiscord','Share for this session','Radio','pill primary'))
    }
    case 'connectDiscord':{
      await native('presence',{client:$('#discordId').value.trim()})
      m.discord=true;lastPresence=null;toast('Connected to Discord');break
    }
    case 'tasteFile':{
      const data=await native('settingsFile')
      if(!data)return
      m.pendingTaste=importTaste(data)
      return modal('Personalize discovery','<p>Use '+m.pendingTaste.length+' artist preferences in Made for you and song radio. This replaces previously imported preferences. Play counts and accounts stay separate.</p><p>'+m.pendingTaste.slice(0,5).map(([name])=>esc(name)).join(' · ')+'</p>'+b('useTaste','Use preferences','Check','pill primary'))
    }
    case 'useTaste':p.nikoTaste=m.pendingTaste;m.pendingTaste=null;toast('Discovery updated');break
    case 'forgetTaste':delete p.nikoTaste;toast('Imported preferences removed');break
    case 'nikoImport':{
      if(m.room)throw Error('Leave the room before importing settings')
      const raw=await native('settingsFile')
      if(!raw)return
      const patch=nikoPrefs(raw)
      for(const field of android?['spatial','crossfade','hideVolume']:['stopRemoved','wifiOnly','hideStatus'])delete patch[field]
      if(!Object.keys(patch).length)throw Error('No compatible preferences for this device')
      m.pendingNiko=patch
      const rows=Object.entries(patch).map(([key,value])=>{
        const label=key[0].toUpperCase()+key.slice(1).replace(/[A-Z]/g,c=>' '+c.toLowerCase())
        const show=v=>v===true?'On':v===false?'Off':String(v)
        return '<div class="setting">'+esc(label)+'<span>'+esc(show(p[key]))+' → '+esc(show(value))+'</span></div>'
      }).join('')
      return modal('Review Niko settings','<p>Only these preferences will change. Accounts, listening history and library files stay separate.</p>'+rows+b('nikoApply','Apply settings','Check','pill primary'))
    }
    case 'nikoApply':case 'nikoUndo':{
      const undo=act==='nikoUndo',patch=undo?m.lastNiko:m.pendingNiko
      if(!patch||m.room)return
      const old=Object.fromEntries(Object.keys(patch).map(key=>[key,p[key]]))
      Object.assign(p,patch)
      try{await preferences();await apply()}
      catch(error){Object.assign(p,old);await preferences();throw error}
      m.lastNiko=undo?null:old;m.pendingNiko=null
      toast(undo?'Settings restored':'Niko settings applied')
      break
    }
    case 'switch':
      if(v==='hostOnly')return party.command('setHostOnlyControl',{enabled:!m.room.hostOnlyControl})
      if(v==='automix'){
        if(!p.automix&&!p.crossfade)await setting('crossfade',6)
        await setting('automix',!p.automix)
      }else if(v==='spatial'||v==='skipSilence'||v==='timerFade')await setting(v,!p[v])
      else p[v]=!p[v]
      if(v==='cacheLyrics'&&!p.cacheLyrics)localStorage.removeItem('nova.translated.v1')
      if(v==='freshPicks')await apply()
      if(v==='chartShelf'&&p.appleGuest)run(()=>online.releases())
      if(['ytGuest','spotifyPublic','appleGuest','autoSearch','archiveSearch'].includes(v))blend.reset()
      break
    case 'preset':await native('eq',{gains:presets[v]});p.gains=presets[v].slice();break
    case 'timer':return modal('Sleep timer',[[0,'Off'],[-1,'After this track'],[900,'15 minutes'],[1800,'30 minutes'],[2700,'45 minutes'],[3600,'1 hour']].map(([val,label])=>item('setTimer',label,'Timer',val)).join(''))
    case 'setTimer':await native('timer',{seconds:+v});m.status.timer=+v;toast(+v?'Sleep timer set':'Sleep timer off');break
    case 'menu':{
      const t=m.get(list[+num])
      if(!m.detailQuery)return menu(t,slot,+num)
      const source=s.playlists.find(l=>l.id===m.page)?.tracks
      const count=list.slice(0,+num).filter(id=>id===t.id).length
      const at=source?.map((id,i)=>id===t.id?i:-1).filter(i=>i>=0)[count]
      return menu(t,slot,at??+num)
    }
    case 'currentMenu':return menu(m.current)
    case 'enqueue':await transport(act,{id:m.chosen.id,next:v==='next'});toast('Queue updated');return
    case 'forget':return modal('Remove from Nova?','<p>The audio file stays on your device. This removes the song from playlists and history.</p>'+b('forgot','Remove','Trash2','pill primary'))
    case 'forgot':{
      const current=m.current.id
      m.tracks=m.tracks.filter(t=>t!==m.chosen);m.reindex();await apply()
      await loadQueue(m.current.id===current?m.pos:0,m.playing)
      if(m.page==='detail')return go('library')
      break
    }
    case 'addTo':return modal('Add to playlist',item('create','New playlist','Plus','withTrack')+s.playlists.map(l=>item('add',l.name,'ListMusic',l.id)).join(''))
    case 'add':await apply(act,{playlist:v,id:m.chosen.id});toast('Added to playlist');break
    case 'earlier':case 'later':await apply('movePlaylist',{playlist:m.page,from:+v,to:+v+(act==='earlier'?-1:1)});break
    case 'drop':await apply(act,{playlist:m.page,index:+v});break
    case 'create':case 'rename':return modal(act==='create'?'New playlist':'Rename playlist',input('listName','Playlist name',act==='rename'?s.playlists.find(l=>l.id===m.page).name:'','My playlist','text','maxlength="100"')+b('saveList','Save','Check','pill primary',act==='rename'?'rename':v))
    case 'saveList':{
      const name=$('#listName').value
      if(v==='rename')await apply('rename',{playlist:m.page,name})
      else {await apply('create',{name,ids:v==='withTrack'?[m.chosen.id]:[]});return go(m.state.playlists[m.state.playlists.length-1].id)}
      break
    }
    case 'edit':return modal('Playlist options',item('rename','Rename','PenLine')+item('askDelete','Delete playlist','Trash2'))
    case 'askDelete':return modal('Delete playlist?',b('delete','Delete playlist','Trash2','pill primary'))
    case 'delete':await apply(act,{playlist:m.page});m.tab='playlists';return go('library')
    case 'clearHistory':return modal('Clear playback history?',b('clearConfirmed','Clear history','Trash2','pill primary'))
    case 'clearConfirmed':m.years={};await apply('clearHistory');break
    case 'importMenu':return modal('Add music',item('import','Choose audio files','FileMusic')+item('scan',android?'Scan device music':'Add a folder','FolderPlus')+item('netSources','Music sources','Folder')+item('link','Stream or download a link','Link2'))
    case 'import':case 'scan':return addTracks(await native(act))
    case 'link':return linkForm()
    case 'saveRemote':return download(m.chosen.src,m.chosen.title,m.chosen)
    case 'download':case 'stream':{
      const url=cleanLink($('#url').value)
      const title=$('#title').value.trim()||'Online track'
      if(act==='download')return download(url,title)
      return addTracks([{id:'web-'+Date.now(),title,src:url,artist:new URL(url).hostname,album:'Streams',duration:0,remote:true}],true)
    }
    case 'replayYear':m.year=+v;break
    case 'copyReplay':{
      const info=replay(m.year,m.years,m.byId)
      if(info){try{await navigator.clipboard.writeText(info.summary);toast('Replay summary copied')}catch{modal('Replay',input('summary','Listening summary',info.summary))}}
      return
    }
    case 'clearTranslations':localStorage.removeItem('nova.translated.v1');translations.clear();toast('Translation cache cleared');break
    case 'useTranslation':m.translated=cachedLyrics(m.current,p.language);break
    case 'translate':
      if(m.translated||m.translating){stopTranslation();break}
      return modal('Translate lyrics',(p.cacheLyrics&&cachedLyrics(m.current,p.language)?b('useTranslation','Use saved translation','Folder','pill soft'):'')+'<p>Send this song’s lyric text to your own LibreTranslate server in batches. Target language is '+esc(languages[p.language])+'. You can change it in Settings. Supported languages depend on your server.</p>'+input('translator','HTTPS endpoint','','https://…/translate','url','autocomplete="off"')+b('translateConfirm','Send and translate','AudioLines','pill primary'))
    case 'translateConfirm':return translateLyrics()
    case 'copyLyrics':{
      const text=m.lines.map((l,i)=>[l.text,l.background?.text,m.translated?.[i]?.main,m.translated?.[i]?.background].filter(Boolean).join('\n')).join('\n')
      try{await navigator.clipboard.writeText(text);toast('Lyrics copied')}catch{modal('Lyrics','<textarea class="copytext" readonly>'+esc(text)+'</textarea>')}
      return
    }
    case 'findLyrics':requestLyrics(m.current,true);break
    case 'lyrics':{
      stopTranslation()
      const t=m.current,text=await native('lyrics')
      if(!text)return
      const r=await engine({action:{type:'lyrics',text}})
      t.lyrics=text;delete t.lyricSource;if(t===m.current)m.lines=r.lines
      break
    }
    case 'line':if(m.lines[+v].timed)return seek(Math.max(0,(m.lines[+v].ms+p.offset)/1000));return
    case 'join':case 'host':{
      let url=$('#server').value.trim(),code=$('#code').value.trim()
      const name=$('#nickname').value.trim()
      if(act==='join'&&code.includes('://')){
        const invite=parseInvite(code)
        $('#server').value=invite.server;$('#code').value=invite.code
        return toast('Check the server address, then tap Join room')
      }
      m.server=url
      const room=act==='host'?await party.create(url,name):await party.join(url,name,code)
      if(!room)return
      if(room){p.name=name;await native('skipSilence',{value:false});await native('speed',{value:1});if(!android){await native('automix',{value:false});await native('crossfade',{value:0})}await native('repeat',{mode:'off'});if(act==='host')shareQueue()}
      break
    }
    case 'shareQueue':return shareQueue()
    case 'kick':return party.command('kick',{memberId:v})
    case 'leave':return modal('Leave this room?','<p>You can’t rejoin this room for 24 hours.</p>'+b('left','Leave room','X','pill primary'))
    case 'left':await party.leave();break
    case 'copy':try{await navigator.clipboard.writeText(party.invite);toast('Invite copied')}catch{modal('Invite link',input('invite','Copy link',party.invite))}return
    default:return
  }
  render();dirty()
}
function paint(el){el.style.setProperty('--pct',(el.value-el.min)/(el.max-el.min)*100+'%')}
async function setting(key,value){
  const p=m.settings
  if(m.room&&['speed','crossfade','skipSilence','automix'].includes(key))throw Error('Leave the room to change playback timing')
  if(key.startsWith('eq')){
    const gains=p.gains.slice();gains[+key.slice(2)]=value
    await native('eq',{gains});p.gains=gains
    document.querySelectorAll('.chips .active').forEach(n=>n.classList.remove('active'))
  }else{
    await native(key,{value});p[key]=value
  }
  dirty()
}
const setQuality=()=>native('quality',{wifi:+m.settings.wifiRate,mobile:+m.settings.cellRate})
async function preferences(){
  if(android)await setQuality()
  const p=m.settings
  await native('timerFade',{value:p.timerFade})
  await native('skipSilence',{value:p.skipSilence});await native('volume',{value:p.volume});await native('speed',{value:p.speed})
  await native('repeat',{mode:m.state.repeat})
  if(!android){await native('automix',{value:p.automix});await native('spatial',{value:p.spatial});await native('crossfade',{value:p.crossfade})}
  await native('eq',{gains:p.gains}).catch(toast)
}
let swipe
document.addEventListener('touchstart',e=>{
  const el=e.target.closest('.track .lead[data-act=track],.songHit[data-act=netListen]')
  const point=e.touches[0]
  swipe=m.settings.swipeNext&&el&&e.touches.length===1&&!m.room?
    {el,x:point.clientX,y:point.clientY}:null
},{passive:true})
document.addEventListener('touchcancel',()=>{swipe=null})
document.addEventListener('touchend',e=>{
  const start=swipe,point=e.changedTouches[0]
  swipe=null
  if(!start||!start.el.isConnected||m.room||point.clientX-start.x<68||Math.abs(point.clientY-start.y)>35)return
  e.preventDefault()
  const {act,val}=start.el.dataset
  if(act==='netListen')return run(()=>online.action('netNext',val))
  const [slot,i]=val.split(':'),id=m.lists[slot]?.[+i]
  if(id)run(async()=>{await transport('enqueue',{id,next:true});toast('Playing next')})
},{passive:false})
document.addEventListener('click',e=>{
  const el=e.target.closest('[data-act]')
  if(el&&!el.disabled)run(()=>action(el.dataset.act,el.dataset.val||''))
  else if(e.target===dialog){
    const box=dialog.getBoundingClientRect()
    if(e.clientX<box.left||e.clientX>box.right||e.clientY<box.top||e.clientY>box.bottom)dialog.close()
  }
})
document.addEventListener('input',e=>{
  const el=e.target,key=el.dataset.range
  if(el.id==='netQuery')onlineInput(el.value,m)
  if(el.id==='search'){
    m.query=el.value;m.limit=100;if(!m.query)m.scope='all'
    if(m.page!=='search'){m.scope='all';go('search')}else search()
  }
  if(!key)return
  paint(el)
  if(key==='seek'){
    dragSeek=true
    document.querySelectorAll('.pos').forEach(n=>n.textContent=clock(+el.value))
    return
  }
  const output=$('[data-out="'+key+'"]')
  if(output)output.textContent=key==='volume'?Math.round(el.value*100)+'%':el.value+(key==='speed'?'×':key==='crossfade'?' s':' dB')
  run(()=>setting(key,+el.value))
})
document.addEventListener('change',e=>{
  const pref=e.target.dataset.pref
  if(pref&&options[pref]&&Object.prototype.hasOwnProperty.call(options[pref],e.target.value)){
    if(pref==='language')stopTranslation()
    m.settings[pref]=e.target.value;if(android&&['wifiRate','cellRate'].includes(pref))run(setQuality);if(pref==='market'){online.marketChanged();blend.reset()}dirty();render();return
  }
  const key=e.target.dataset.range
  if(key==='seek'){dragSeek=false;run(()=>seek(+e.target.value))}
  if(key==='volume'){renderPlayer(m);if(m.page==='sound')render()}
})
let from
document.addEventListener('dragstart',e=>{const row=e.target.closest('[data-qi]');if(row){from=+row.dataset.qi;e.dataTransfer.setData('text/plain',String(from))}})
document.addEventListener('dragover',e=>{if(e.target.closest('[data-qi]'))e.preventDefault()})
document.addEventListener('drop',e=>{const row=e.target.closest('[data-qi]');if(row&&from!=null){e.preventDefault();run(()=>transport('move',{from,to:+row.dataset.qi}))}})
document.addEventListener('dragend',()=>from=null)
document.addEventListener('keydown',e=>{
  if(e.key==='Escape'&&!dialog.open){back();return}
  if(e.key==='Enter'&&dialog.open&&e.target.tagName==='INPUT'){e.preventDefault();dialog.querySelector('.primary')?.click();return}
  if(e.key==='Enter'&&e.target.id==='detailQuery'){e.preventDefault();run(()=>action('detailFind',''));return}
  if(e.key==='Enter'&&e.target.id==='netFilter'){e.preventDefault();run(()=>online.action('netFilter'));return}
  if(e.key==='Enter'&&e.target.id==='netQuery'){e.preventDefault();e.target.blur();run(()=>online.action('netSearch'));return}
  if(e.key==='Enter'&&e.target.id==='search'){remember();e.target.blur();if(m.query.trim()){if(m.page!=='search')go('search');run(()=>blend.search(true))};return}
  if(dialog.open||e.target.tagName==='INPUT')return
  if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();$('#search').focus()}
  if(e.code==='Space'){e.preventDefault();run(()=>transport('toggle'))}
  if(['ArrowLeft','ArrowRight'].includes(e.key)){e.preventDefault();run(()=>seek(Math.min(m.duration,Math.max(0,m.pos+(e.key==='ArrowLeft'?-5:5)))))}
})
window.addEventListener('resize',()=>{if($('#search'))$('#search').placeholder=innerWidth<570?'Search all music':'Search songs, artists, albums and playlists'})
window.novaIntent=intent=>run(()=>{
  if(intent.type==='invite'){m.inviteCode=intent.code;if(intent.server)m.server=intent.server;go('room')}
  if(intent.type==='tracks')return addTracks(intent.tracks,true)
  if(intent.type==='share')linkForm(intent.url)
})
async function boot(){
  const saved=JSON.parse((await native('load'))||'null')
  if(saved){
    m.years=saved.years||{}
    m.settings={...defaults,...saved.settings}
    m.tracks=[...demo.map(t=>({...t,lyrics:saved.tracks?.find(s=>s.id===t.id)?.lyrics})),...(saved.tracks||[]).filter(t=>!t.demo&&!t.remote)]
    m.state=saved.state||initialQueue();m.pos=saved.position||0
  }
  m.tracks.push(...recordings)
  m.reindex()
  await apply()
  if(!m.state.queue.length){m.state={...m.state,...initialQueue()};await apply()}
  m.page=Object.prototype.hasOwnProperty.call(options.landing,m.settings.landing)?m.settings.landing:'home'
  render()
  await preferences()
  const active=await native('status')
  if(active.index>=0){started=true;await poll()}
  run(async()=>{await online.status();if(m.page==='search'&&m.query)blend.search()})
  if(m.page==='home')refreshHome()
  document.addEventListener('visibilitychange',()=>{
    if(!document.hidden&&m.page==='home')refreshHome()
  })
  if(android)await native('ready')
  if(!saved)dirty()
  setInterval(()=>{if(!document.hidden&&m.page==='home')refreshHome()},1800000)
  setInterval(()=>run(poll),350)
  document.addEventListener('visibilitychange',()=>{if(document.hidden)save();else run(poll)})
}
boot().catch(err=>{$('main').innerHTML='<h2>Nova could not start</h2><p>'+esc(err.message||err)+'</p>';toast(err)})
