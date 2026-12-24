import {songIndex,collectLibrary,downloadQueue} from './playable.js'
import {native} from './bridge.js'
import {icon} from './icons.js'
import {esc,clock} from './model.js'
import {matcher,spotifyLists,youtubeList,listenCounter} from './matching.js'
import {btn as b,ib,input,$,cover} from './views.js'
import './online.css'

const names={songs:'Play now',catalog:'Catalog',spotify:'Spotify',youtube:'YouTube',personal:'Files'}
const icons={songs:'AudioLines',catalog:'Search',spotify:'Disc3',youtube:'Radio',personal:'Folder'}
const call=(method,parameters={})=>native('online',{...parameters,method})
const n={source:'songs',scanId:0,account:{},rows:[],draft:'',serial:0,folders:[]}
const pill=(act,label,symbol,value='',style='soft')=>b('net'+act,label,symbol,'pill '+style,value,17)
const countListen=listenCounter()
const ready=()=>['songs','catalog','personal'].includes(n.source)||n.account[n.source]
const connect=source=>pill('Setup',source==='youtube'?'Add API key':'Connect Spotify','Link2',source,'primary')
const librarySearch={scope:'all',limit:20}
let cachedTracks,lookup
function playable(m){
  if(m.tracks!==cachedTracks){cachedTracks=m.tracks;lookup=songIndex(m.tracks)}
  return lookup(n.draft,librarySearch.scope)
}
function libraryResults(m){
  const tracks=playable(m)
  const cloud=m.tracks.filter(t=>t.remote).length
  const picker=['all','cloud','device'].map((key,i)=>pill('Scope',['All','Online · '+cloud,'Device'][i],'',key,key===librarySearch.scope?'active':'soft')).join('')
  const rows=tracks.slice(0,librarySearch.limit).map((t,i)=>{
    const playing=m.current.id===t.id&&m.playing
    return `<div class="netrow playable ${playing?'current':''}">
      <button class="songHit" data-act="netListen" data-val="${i}" aria-label="${playing?'Pause':'Play'} ${esc(t.title)}">
       ${cover(t)}<span class="caption"><strong>${esc(t.title)}</strong><small>${esc(t.artist)} · ${t.demo?'Nova Sessions':t.publicDomain?'Musopen':t.remote?'Online':'On device'}${t.duration?' · '+clock(t.duration):''}</small></span>
      </button>
      ${ib('netNext','Play next','CornerDownRight',i)}${ib('netListen',playing?'Pause':'Play',playing?'Pause':'Play',i,'play')}
    </div>`
  }).join('')
  const empty=librarySearch.scope==='cloud'&&!cloud?'Connect a folder or playlist to stream your music.':'No playable songs found. Try Chopin, Mozart or Grieg, or connect your own music.'
  return `<div class="playable-head"><div class="chips">${picker}</div>${tracks.length?pill('Mix','Shuffle','Shuffle'):''}</div>${rows||'<p class="netnotice">'+empty+'</p>'}
    ${tracks.length>librarySearch.limit?pill('ShowSongs','Show more','ChevronDown'):''}`
}
function drawLibrary(m){
  const target=$('#playableRows')
  if(target){
    target.innerHTML=libraryResults(m)
    const controls=$('.librarytools')
    if(controls&&!n.scan&&!n.saving)controls.outerHTML=libraryTools(m,false)
  }
}
function libraryTools(m,report=true){
  if(n.saving)return '<div class="actions netnotice" role="status">'+esc(n.stopping?'Finishing current song…':n.progress)+pill('StopSave','Stop','X')+'</div>'
  const eligible=librarySearch.scope==='cloud'?playable(m).filter(t=>t.id.startsWith('net-')):[]
  const offline=eligible.length>0&&eligible.length<=100?pill('Save','Save offline','Download'):''

  if(n.scan)return `<div class="actions netnotice" role="status">${esc(n.scan)}${pill('StopScan','Cancel','X')}</div>`
  return `<div class="actions librarytools">${pill('Setup','Connect library','FolderPlus','index') + b('import','Import files','Plus','pill outline') + (n.root?pill('Refresh','Refresh','RefreshCw'):'') + offline}</div>
    ${report&&n.report?'<p class="netnotice" role="status">'+esc(n.report)+'</p>':''}`
}

function description(){
  switch(n.source){
    case 'songs':return 'Stream public-domain music or play your own files. No sign-in needed.'
    case 'catalog':return 'Search iTunes metadata. Nova plays matching files from your library.'
    case 'spotify':return n.account.spotify?'Find Spotify tracks and playlists. Play matching copies here.':'Connect Spotify or import your library JSON to match your files.'
    case 'youtube':return n.account.youtube?'Find YouTube music videos and play matching songs in your library.':'Add a YouTube Data API key to browse music videos and playlists.'
    case 'personal':return 'Browse a WebDAV folder or a playlist one folder at a time. Use Connect library in Play now to search subfolders.'
  }
}
function controls(){
  if(n.source==='personal')return `<div class="actions">${pill('Setup','Connect my files','FolderPlus','personal','primary')}${b('link','Stream a link','Link2','pill outline')}</div>`
  if(!ready())return ''
  return `<div class="netform"><label>${icon('Search',20)}<input id="netQuery" type="search" aria-label="Online song or artist" placeholder="Song or artist" maxlength="200" value="${esc(n.draft)}" autocomplete="off" enterkeyhint="search"></label>
    ${pill('Search','Search','Search','','primary')}</div>`
}
function connections(m){
  if(n.source==='songs')return libraryTools(m)
  if(n.source==='personal')return ''
  const account=n.account,sp=n.source==='spotify'
  if(n.source==='catalog')return !n.spec?'<div class="actions">'+pill('Tab','My playable songs','AudioLines','songs')+pill('Setup','Connect library','FolderPlus','index')+'</div>':''
  if(sp&&account.pending)return `<div class="actions"><p>Finish signing in through your browser.</p>${pill('Disconnect','Cancel','X','spotify')}</div>`
  const file=sp?pill('ExportFile','Import Spotify JSON','FileMusic'):''
  if(!ready())return `<div class="actions">${connect(n.source)}${file}${sp&&account.problem?'<p>'+esc(account.problem)+'</p>':''}</div>`
  return `<div class="actions">${sp?pill('Browse','Liked Songs','Heart','liked')+pill('Browse','Playlists','ListMusic','playlists')+file:pill('VideoList','Public playlist','ListMusic')}
    ${pill('Disconnect',sp?'Disconnect':'Remove key','X',n.source,'outline')}</div>`
}
function resultRow(r,i,match){
  const personal=n.source==='personal'
  const folder=r.playlist||r.folder
  const title=esc(r.title)
  const meta=[r.artist,r.album,r.ms?clock(r.ms/1000):r.format].filter(Boolean).map(esc).join(' · ')
  const visual=icon(folder?'Folder':personal?'AudioLines':icons[n.source]==='Search'?'Music2':icons[n.source],20)
  let actions=''
  if(folder)actions=pill('Folder','Browse','ChevronRight',i)
  else if(personal)actions=ib('netAdd','Add to session','Plus',i)+pill('Play','Play','Play',i,'primary')
  else{
    if(match)actions=pill('Copy','Play','Play',i,'primary')
    else actions=pill('FindCopy','Find a copy','Search',i,'outline')
  }
  return `<div class="netrow"><i>${visual}</i><span class="caption"><strong title="${title}">${title}</strong><small>${meta||'Folder'}</small></span><div class="actions">${actions}</div></div>`
}
function results(m){
  if(!n.spec)return ''
  const {method,q,name}=n.spec
  const local=n.source==='personal',songs=n.rows.filter(t=>t.src)
  const find=matcher(m.tracks)
  const matches=n.rows.map(r=>r.src||r.folder||r.playlist?null:find(r))
  const persistent=matches.filter(t=>t&&!t.remote)
  const list=['liked','playlist','exportTracks','youtubePlaylist'].includes(method)
  const title=name||'Results for “'+q+'”'
  const back=method==='exportTracks'?pill('Lists','All imported lists','ArrowLeft'):local&&n.folders.length?pill('Up','Up','ArrowLeft'):method==='playlist'?pill('Browse','Playlists','ArrowLeft','playlists'):''
  const actions=local&&songs.length?pill('All','Play all','Play','','primary')+pill('Add','Add all','Plus','all')
    :list&&persistent.length?pill('Import','Import '+persistent.length+' matches','ListPlus','','primary'):''
  const summary=list?`<p>${persistent.length} local matches from ${n.rows.length} loaded songs. Import keeps these in playlist order.</p>`:''
  return `<section class="netresults"><div class="band"><h2>${esc(title)}</h2><div class="actions">${back}${actions}</div></div>${summary}
  ${local&&n.allFiles?.length?`<div class="netfilter"><label class="search">${icon('Search',16)}<input type="search" id="netFilter" aria-label="Search this folder" value="${esc(n.filter)}" placeholder="Search this folder"></label>${pill('Filter','Find','Search')}${n.filter?ib('netClear','Clear filter','X'):''}</div>`:''}
  ${n.truncated?'<p>Showing the first 500 files and folders.</p>':''}
  ${n.rows.slice(0,n.limit).map((row,i)=>resultRow(row,i,matches[i])).join('')}
  ${n.rows.length>n.limit?pill('Show','Show more','ChevronDown'):''}
  <div role="status"  class="netstatus">${n.loading?'Loading…':n.error?esc(n.error):!n.rows.length?(local?(n.filter?'No matching titles. Clear the filter to see all files.':'No supported audio files in this location.'):'No accessible results. Try another search.'):' '}</div>
  <div class="actions">${n.error?pill('Retry','Try again','RefreshCw'):n.next&&!n.loading?pill('More','Load more','ChevronDown'):''}
</div></section>`
}
export function onlineView(m){
  return `<div class="online"><div class="heading"><h1>Online</h1>${ib('netSettings','Music connections','Settings2','','round')}</div>
    <div class="chips">${Object.entries(names).map(([id,label])=>b('netTab',label,icons[id],'pill '+(n.source===id?'active':'soft'),id,16)).join('')}</div>
    <div class="nethero"><div class="rings" aria-hidden="true">${icon('AudioLines',50)}</div>
      <h2>${n.source==='personal'?'Your online library':n.source==='songs'?'Play in Nova':n.source==='catalog'?'Find a song':'Search '+names[n.source]}</h2>
      ${controls()}<p>${description()}</p></div>
    ${connections(m)}${n.source==='songs'?'<div id="playableRows">'+libraryResults(m)+'</div>':results(m)}</div>`
}
function reset(){
  n.serial++
  Object.assign(n,{spec:null,limit:100,rows:[],allFiles:null,filter:'',exports:null,next:null,error:'',loading:false,truncated:false})
}
let pollTimer
export function onlineInput(s,m){n.draft=s;librarySearch.limit=20;drawLibrary(m)}
export function onlineController({m,render,modal,go,toast,apply,addTracks,transport,mergeTracks}){
  const paint=()=>{if(m.page==='online')render()}
  const tab=key=>{
    reset();n.source=key;n.folders=[]
    if(m.page!=='online')go('online')
    else{render();$('main').scrollTop=0}
  }
  async function status(){
    const before=n.account
    const account=await call('status')
    n.account=account
    clearTimeout(pollTimer)
    if(account.pending)pollTimer=setTimeout(()=>status().catch(toast),1200)
    if(before.pending&&!account.pending)toast(account.spotify?'Spotify connected':account.problem||'Sign-in cancelled')
    if(JSON.stringify(before)!==JSON.stringify(account))paint()
  }
  async function load(spec,more=false){
    if(!more)reset()
    if(n.loading)return
    n.spec=spec
    const serial=++n.serial
    n.loading=true;n.error='';paint()
    try{
      const page=await call(spec.method,{...spec,cursor:more?n.next:''})
      if(serial!==n.serial)return
      n.rows.push(...page.items)
      if(spec.method==='personal')n.allFiles=n.rows
      n.limit=n.rows.length
      n.next=page.next
      n.truncated=page.truncated
    }catch(e){
      if(serial===n.serial)n.error=String(e?.message||e)
    }finally{
      if(serial===n.serial){n.loading=false;paint()}
    }
  }
  function tick(data){
    const track=m.current
    const time=countListen({enabled:n.account.listenbrainz&&!track.demo&&!track.remote,playing:data.playing,
      key:m.state.queue[m.state.index]?.key,duration:data.duration||track.duration,now:performance.now(),time:Math.floor(Date.now()/1000)})
    if(time)call('scrobble',{time,title:track.title,artist:track.artist,album:track.album}).catch(()=>toast('Could not submit this listen to ListenBrainz'))
  }
  async function scan(url){
    const scanId=++n.scanId
    const stale=()=>scanId!==n.scanId
    n.scan='Connecting…';n.report='';paint()
    try{
      const page=await collectLibrary(url,url=>call('personal',{url}),({done,folders,songs})=>{
        n.scan='Folders '+done+' / '+folders+' · '+songs+' songs'
        if(!stale()&&n.source==='songs')paint()
      },stale)
      if(!page||stale())return
      n.root=url
      if(page.songs.length)await mergeTracks(page.songs)
      n.report=page.songs.length+' playable songs'+(page.skipped?' · '+page.skipped+' inaccessible folders':'')+(page.limited?' · limit reached':'')+' · This session'
      librarySearch.scope='cloud'
      if(n.source!=='songs'||m.page!=='online')toast(n.report)
    }catch(e){if(!stale())n.report=e.message||String(e)}
    finally{if(!stale()){n.scan='';paint()}}
  }
  function setup(key){
    const config={
      listenbrainz:['Connect ListenBrainz','ListenBrainz user token','Enable public listening history for local files this session. After half a track or four minutes, Nova sends its title, artist, album and start time to ListenBrainz. Disconnect in Music connections.','','Enable sharing'],
      spotify:['Connect Spotify','Spotify client ID','Register this redirect URI in your Spotify app settings. Authorize read access in your browser. Never enter a client secret.','<code>http://127.0.0.1:43821/callback</code>','Sign in'],
      youtube:['YouTube search','YouTube Data API v3 key','Restrict your Google Cloud key to YouTube Data API v3. Nova uses it only for music video searches.','','Use key'],
      index:['Connect library','HTTPS folder or playlist','Choose your own WebDAV share, M3U or XSPF playlist. Nova will read the song list and subfolders for this session. Use a read-only link without a login prompt.','','Connect'],
      personal:['Connect my files','HTTPS folder or playlist','Use a read-only share with no password or a UTF-8 M3U with audio files in the same folder or below it. Only connect music you own or have permission to play.','','Browse']
    }[key]
    const [title,label,help,extra,submit]=config
    modal(title,`<div class="netsetup"><p>${help}</p>${extra}${input('netValue',label,'',['personal','index'].includes(key)?'https://…':'',['youtube','listenbrainz'].includes(key)?'password':'text','autocomplete="off" autocapitalize="none" spellcheck="false"')}<small>For this session only</small>${pill('Confirm',submit,key==='spotify'?'ArrowUpRight':'Check',key,'primary')}</div>`)
  }
  function saveSelection(){
    const selected=playable(m).filter(t=>t.remote&&t.id.startsWith('net-'))
    if(!selected.length)return toast('Choose a connected library first')
    if(selected.length>100)return toast('Narrow the search to 100 songs or fewer')
    n.selected=selected
    const count=selected.filter(t=>!m.tracks.some(x=>x.savedFrom===t.id)).length
    modal('Save offline',`<div class="netsetup"><p>Save ${selected.length} ${selected.length===1?'song':'songs'} in order. ${count} ${count===1?'file needs':'files need'} downloading. Each can be up to 256 MiB. Keep Nova open and only save music you have permission to copy.</p>
      ${input('offlineName','Playlist name',n.draft.trim().slice(0,90)||'Offline mix','','text','maxlength="100"')}
      ${pill('StartSave','Save playlist','Download','','primary')}</div>`)
  }
  async function saveBatch(){
    if(n.saving||!n.selected)return
    const name=$('#offlineName').value.trim()||'Offline mix'
    const queue=n.selected;n.selected=null
    n.saving=true;n.stopping=false
    try{
      const result=await downloadQueue(queue,m.tracks,
        song=>native('download',{url:song.src,title:song.title,wifiOnly:m.settings.wifiOnly}),
        song=>mergeTracks([song]),(i,total)=>{
          n.progress='Saving '+i+' of '+total
          paint()
        },()=>n.stopping)
      if(result.ids.length)await apply('create',{name,ids:result.ids})
      const skipped=queue.length-result.ids.length
      n.report=(n.stopping?'Stopped. ':'')+'Saved '+result.ids.length+' of '+queue.length+(queue.length===1?' song':' songs')+(skipped?' · '+(result.reason||'Run again to continue'):'')
      toast(n.report)
    }finally{n.saving=false;paint()}
  }

  async function action(act,v){
    switch(act){
      case 'netSave':return saveSelection()
      case 'netStartSave':return saveBatch()
      case 'netStopSave':n.stopping=true;return paint()
      case 'netTab':return tab(v)
      case 'netStopScan':n.scanId++;n.scan='';n.report='Scan cancelled';return paint()
      case 'netRefresh':return scan(n.root)
      case 'netScope':librarySearch.scope=v;librarySearch.limit=20;return drawLibrary(m)
      case 'netShowSongs':librarySearch.limit+=50;return drawLibrary(m)
      case 'netListen':case 'netMix':case 'netNext':{
        const songs=playable(m),song=songs[+v]
        if(!song)return
        if(act==='netNext'){await transport('enqueue',{id:song.id,next:true});return toast('Playing next')}
        if(act==='netListen'&&song.id===m.current.id&&m.playing)return transport('toggle')
        const start=Math.max(0,Number(v)-30)
        return transport('play',{ids:songs.slice(start,start+200).map(t=>t.id),index:Number(v)-start,shuffle:act==='netMix'})
      }
      case 'netFindCopy':{
        const row=n.rows[v];n.draft=row.title.slice(0,200)
        librarySearch.scope='all';tab('songs')
        return toast('No exact match. Choose your file or connect a library.')
      }
      case 'netBrowse':case 'netFromSearch':
        n.draft=act==='netBrowse'?'':m.query.trim().slice(0,200)
        librarySearch.scope='cloud';librarySearch.limit=20;tab('songs')
        return $('#netQuery')?.focus({preventScroll:true})
      case 'netSettings':return modal('Music connections', ['spotify','youtube','personal','listenbrainz'].map(key=>{
        if(key==='listenbrainz')return b(n.account.listenbrainz?'netDisconnect':'netSetup',n.account.listenbrainz?'Disconnect ListenBrainz':'Connect ListenBrainz','AudioLines','navlink',key)
        const on=n.account[key]||(key==='spotify'&&n.account.pending)
        return b(on?'netDisconnect':'netSetup',on?(key==='youtube'?'Remove YouTube key':'Disconnect Spotify'):key==='personal'?'Connect my files':'Connect '+names[key],icons[key],'navlink',key)
      }).join('')+'<p>Connections last for this app session. Only Spotify sign-in uses your browser.</p>')
      case 'netSetup':return setup(v)
      case 'netConfirm':{
        const value=$('#netValue').value.trim()
        $('#netValue').value=''
        if(!value)throw Error('Enter a value to connect')
        if(v==='listenbrainz'){
          toast('Checking ListenBrainz token…')
          await call('listenKey',{key:value});await status()
          return toast('Local listening history sharing enabled')
        }
        if(v==='index'){
          if(n.source!=='songs'||m.page!=='online')tab('songs')
          return scan(value)
        }
        if(n.source!==v||m.page!=='online')tab(v)
        if(v==='personal'){n.folders=[];return load({method:'personal',url:value,name:'My files'})}
        if(v==='spotify')await call('login',{client:value})
        else await call('youtubeKey',{key:value})
        return status()
      }
      case 'netDisconnect':
        if(v==='listenbrainz'){
          n.account.listenbrainz=false
          countListen({enabled:false})
          await call('listenKey',{key:''});await status()
          return toast('ListenBrainz disconnected')
        }
        if(n.source===v)reset()
        await call(v==='spotify'?'logout':'youtubeKey',{key:''})
        return status()
      case 'netSearch':{
        if(n.source==='songs'){drawLibrary(m);$('#playableRows')?.scrollIntoView({block:'nearest'});return}
        const q=n.draft.trim()
        if(!q){$('#netQuery')?.focus();return toast('Enter a song or artist')}
        return load({method:n.source,q})
      }
      case 'netVideoList':return modal('Public YouTube playlist',input('videoList','Playlist link or ID','','https://music.youtube.com/playlist?list=…')+pill('LoadList','Browse','ListMusic','','primary'))
      case 'netLoadList':return load({method:'youtubePlaylist',playlist:youtubeList($('#videoList').value),name:'YouTube playlist'})
      case 'netExportFile':return modal('Import Spotify data','<div class="netsetup"><p>Choose a Playlist or YourLibrary JSON file from your unzipped Spotify data export, up to 8 MiB. Nova matches the track list to your own library on this device.</p>'+pill('PickFile','Choose JSON file','FileMusic','','primary')+'</div>')
      case 'netPickFile':{
        const before=n.serial
        const raw=await native('spotifyFile')
        if(!raw||n.serial!==before)return
        const lists=spotifyLists(raw)
        reset();n.exports=lists
        return action('netLists')
      }
      case 'netLists':{
        n.spec={method:'export',name:'Spotify export'};n.limit=100
        n.rows=n.exports.map(({title,rows})=>({title,playlist:true,artist:rows.length+' songs'}))
        return paint()
      }
      case 'netShow':n.limit+=100;return paint()
      case 'netBrowse':return load({method:v,name:v==='liked'?'Liked Songs':'Playlists'})
      case 'netFolder':{
        const row=n.rows[v]
        if(n.spec.method==='export'){
          n.spec={method:'exportTracks',name:row.title};n.limit=100;n.rows=n.exports[v].rows
          return paint()
        }
        if(row.playlist)return load({method:'playlist',playlist:row.key,name:row.title})
        n.folders.push(n.spec)
        return load({method:'personal',url:row.url,name:row.title})
      }
      case 'netUp':return load(n.folders.pop())
      case 'netRetry':return load(n.spec,Boolean(n.next))
      case 'netMore':return load(n.spec,true)
      case 'netFilter':case 'netClear':{
        n.filter=act==='netClear'?'':$('#netFilter').value.trim()
        n.rows=n.allFiles.filter(t=>[t.title,t.artist,t.format].join(' ').toLowerCase().includes(n.filter.toLowerCase()))
        n.limit=100
        return paint()
      }
      case 'netAdd':return addTracks(v==='all'?n.rows.filter(t=>t.src):[n.rows[v]])
      case 'netPlay':return addTracks([n.rows[v]],true)
      case 'netAll':return addTracks(n.rows.filter(t=>t.src),true)
      case 'netCopy':{
        const copy=matcher(m.tracks)(n.rows[v])
        if(!copy)return toast('This copy is no longer in your library')
        return transport('play',{ids:[copy.id],index:0})
      }
      case 'netImport':{
        const ids=n.rows.map(matcher(m.tracks)).filter(t=>t&&!t.remote).map(t=>t.id)
        if(!ids.length)return toast('No local matches')
        await apply('create',{ids,name:n.spec.name.slice(0,100)})
        m.tab='playlists';go('library');return toast('Imported '+ids.length+' matching songs')
      }
    }
  }
  return {action,status,tick}
}
