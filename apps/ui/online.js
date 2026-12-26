import {recommend,tasteSummary} from './stations.js'
import {discovery,catalogTypes,guestMethods,appendPage} from './discovery.js'
import {spotifyPlaylist,musicVideos} from './niko.js'
import {downloadable,compareVersions} from './library-tools.js'
import {songIndex,collectLibrary,downloadQueue} from './playable.js'
import {videoId} from './youtube.js'
import {native,android} from './bridge.js'
import {icon} from './icons.js'
import {esc,clock} from './model.js'
import {matcher,spotifyLists,youtubeList,listenCounter} from './matching.js'
import {btn as b,ib,input,$,cover} from './views.js'
import './online.css'

const names={songs:'Play now',catalog:'Search online',jellyfin:'Jellyfin',spotify:'Spotify',youtube:'YouTube',personal:'Files'}
const icons={songs:'AudioLines',catalog:'Search',jellyfin:'Library',spotify:'Disc3',youtube:'Radio',personal:'Folder'}
const call=(method,parameters={})=>native('online',{...parameters,method})
const n={source:'songs',scanId:0,account:{},rows:[],draft:'',serial:0,folders:[]}
const pill=(act,label,symbol,value='',style='soft')=>b('net'+act,label,symbol,'pill '+style,value,17)
const countListen=listenCounter(),countLast=listenCounter()
let nowKey=''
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
       ${cover(t)}<span class="caption"><strong>${esc(t.title)}</strong><small>${esc(t.artist)} · ${t.demo?'Nova Sessions':t.publicDomain?(t.genre==='Classical'?'Musopen':t.genre):t.provider==='jellyfin'?'Jellyfin':t.provider==='webdav'?'WebDAV':t.remote?'Online':'On device'}${t.duration?' · '+clock(t.duration):''}</small></span>
      </button>
      ${ib('netNext','Play next','CornerDownRight',i)}${ib('netListen',playing?'Pause':'Play',playing?'Pause':'Play',i,'play')}
    </div>`
  }).join('')
  const more=n.draft.trim()?pill('Search','Search online','Search','','primary'):''
  const empty=librarySearch.scope==='cloud'&&!cloud?'Connect a folder or playlist to stream your music.':'No library matches. Choose Search online or connect a music server.'
  return `<div class="playable-head"><div class="chips">${picker}</div>${tracks.length?pill('Mix','Shuffle','Shuffle'):''}</div>${rows||'<p class="netnotice">'+empty+'</p>'+more}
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
  const eligible=librarySearch.scope==='cloud'?playable(m).filter(t=>downloadable(t)):[]
  const offline=eligible.length>0&&eligible.length<=100?pill('Save','Save offline','Download'):''

  if(n.scan)return `<div class="actions netnotice" role="status">${esc(n.scan)}${pill('StopScan','Cancel','X')}</div>`
  return `<div class="actions librarytools">${pill('Sources','Connect library','FolderPlus') + b('import','Import files','Plus','pill outline') + (n.root?pill('Refresh','Refresh','RefreshCw'):'') + offline}</div>
    ${report&&n.report?'<p class="netnotice" role="status">'+esc(n.report)+'</p>':''}`
}

function description(){
  switch(n.source){
    case 'songs':return 'Type to filter playable tracks. Search online checks the catalog and your connected Jellyfin library.'
    case 'jellyfin':return 'Find songs on your own Jellyfin server and play the original files here.'
    case 'catalog':return 'Search iTunes metadata. Nova plays matching files from your library.'
    case 'spotify':return n.account.spotify?'Find Spotify tracks and playlists. Play matching copies here.':'Connect Spotify or import your library JSON to match your files.'
    case 'youtube':return n.account.youtube?'Play videos in the YouTube player or choose a matching local copy.':'Open a YouTube Music link directly. Sign in with Google or use an API key to search.'
    case 'personal':return 'Browse a WebDAV folder or a playlist one folder at a time. Use Connect library in Play now to search subfolders.'
  }
}
function controls(){
  if(n.source==='personal')return `<div class="actions">${pill('Setup','Connect my files','FolderPlus','personal','primary')}${b('link','Stream a link','Link2','pill outline')}</div>`
  if(!ready())return ''
  return `<div class="netform"><label>${icon('Search',20)}<input id="netQuery" type="search" aria-label="Online song or artist" placeholder="Song, film or artist" maxlength="200" value="${esc(n.draft)}" autocomplete="off" enterkeyhint="search"></label>
    ${pill('Search',n.source==='songs'?'Search online':'Search','Search','','primary')}</div>`
}
function connections(m){
  if(n.source==='songs')return libraryTools(m)
  if(n.source==='personal')return ''
  const account=n.account,sp=n.source==='spotify'
  if(n.source==='jellyfin')return '<div class="actions">'+(account.jellyfin?pill('ServerMusic','All songs','Library')+pill('ServerOff','Disconnect','X','jellyfin'):pill('Server','Connect Jellyfin','Library','jellyfin','primary'))+'</div>'
  if(n.source==='catalog')return '<div class="chips">'+Object.entries(catalogTypes).map(([key,label])=>pill('Kind',label,'',key,(n.kind||'catalog')===key?'active':'soft')).join('')+'</div><div class="actions">'+pill('Charts','Top songs','ChartNoAxesColumn')+pill('Sources','Connect library','FolderPlus')+b('import','Import files','Plus','pill outline')+'</div>'
  if(n.source==='youtube'){
    const google=account.google?pill('Likes','Liked videos','Heart')+pill('Mine','My playlists','ListMusic')+pill('GoogleOff','Sign out','X'):
      account.googlePending?'<p>Finish authorization in your browser.</p>'+pill('GoogleOff','Cancel','X'):
      pill('Google','Sign in with Google','UserRound','','primary')
    return '<div class="actions">'+pill('VideoLink','Open link','Link2')+google+
      (ready()?pill('VideoList','Playlist link','ListMusic'):'')+
      (!account.google&&!account.googlePending?(ready()?pill('Disconnect','Remove API key','X','youtube'):connect('youtube')):'')+
      (account.googleIssue?'<p>'+esc(account.googleIssue)+'</p>':'')+'</div>'
  }
  if(sp&&account.pending)return `<div class="actions"><p>Finish signing in through your browser.</p>${pill('Disconnect','Cancel','X','spotify')}</div>`
  const file=sp?pill('ExportFile','Import Spotify JSON','FileMusic'):''
  if(!ready())return `<div class="actions">${connect(n.source)}${file}${sp&&account.problem?'<p>'+esc(account.problem)+'</p>':''}</div>`
  return `<div class="actions">${sp?pill('SpotifyBrowse','Liked Songs','Heart','liked')+pill('SpotifyBrowse','Playlists','ListMusic','playlists')+pill('SpotifyLink','Playlist link','Link2')+file:pill('VideoList','Public playlist','ListMusic')}
    ${pill('Disconnect',sp?'Disconnect':'Remove key','X',n.source,'outline')}</div>`
}
function resultRow(r,i,match){
  const personal=Boolean(r.src)||n.source==='personal'
  const folder=r.playlist||r.folder
  const title=esc(r.title)
  const collection=r.kind==='album',artist=r.kind==='musicArtist'
  const count=collection&&r.trackCount?r.trackCount+(r.trackCount===1?' track':' tracks'):''
  const meta=[r.released?.slice(0,4),artist?'Artist':collection?r.genre:r.artist,count,collection?r.artist:artist?r.genre:r.album,r.ms?clock(r.ms/1000):r.format].filter(Boolean).map(esc).join(' · ')
  const visual=icon(artist?'UserRound':collection?'Disc3':folder?'Folder':personal?'AudioLines':icons[n.source]==='Search'?'Music2':icons[n.source],20)
  let actions=''
  if(collection||artist)return `<button class="netrow collectionRow" data-act="${collection?'netAlbum':'netArtist'}" data-val="${i}" aria-label="View songs · ${title}"><i>${visual}</i><span class="caption"><strong>${title}</strong><small>${meta}</small></span>${icon('ChevronRight',18)}</button>`
  else if(folder)actions=pill('Folder','Browse','ChevronRight',i)
  else if(n.source==='youtube')actions=pill('Video','YouTube','Play',i,'primary')+ib('netExternal','Open in YouTube Music','ArrowUpRight',i)+(match?pill('Copy','Local copy','Headphones',i):'')
  else if(personal)actions=ib('netAdd','Add to session','Plus',i)+pill('Play','Play','Play',i,'primary')
  else{
    if(match)actions=pill('Copy','Play','Play',i,'primary')
    else actions=pill('FindCopy','Add a copy','Plus',i,'outline')
    if(r.albumKey)actions+=ib('netAlbum','Album tracks','Disc3',i)
    if(r.artistKey)actions+=ib('netArtist','More by this artist','UserRound',i)
  }
  return `<div class="netrow"><i>${visual}</i><span class="caption"><strong title="${title}">${title}</strong><small>${meta||'Folder'}</small></span><div class="actions">${actions}</div></div>`
}
function results(m){
  if(!n.spec)return ''
  const {method,q,name}=n.spec
  const local=['personal','jellyfin'].includes(n.source),songs=n.rows.filter(t=>t.src)
  const find=matcher(m.tracks)
  const matches=n.rows.map(r=>r.src||r.folder||r.playlist||r.kind==='album'||r.kind==='musicArtist'?null:find(r))
  const persistent=matches.filter(t=>t&&!t.remote)
  const list=['liked','playlist','exportTracks','youtubePlaylist'].includes(method)
  const hits=method==='catalog'?songIndex(m.tracks)(q):[]
  const playableRows=hits.length?'<section class="netresults"><div class="band"><h2>Play in Nova</h2>'+pill('Hits','Play all','Play','','primary')+'</div>'+hits.slice(0,8).map((t,i)=>`<div class="netrow playable"><button class="songHit" data-act="netHits" data-val="${i}">${cover(t)}<span class="caption"><strong>${esc(t.title)}</strong><small>${esc(t.artist)} · ${t.remote?'Online':'On device'}</small></span></button>${ib('netHits','Play','Play',i,'play')}</div>`).join('')+'</section>':''
  const title=name||'Results for “'+q+'”'
  const back=n.spec.parent?pill('Parent','Back to results','ArrowLeft'):method==='exportTracks'?pill('Lists','All imported lists','ArrowLeft'):local&&n.folders.length?pill('Up','Up','ArrowLeft'):method==='playlist'?pill('SpotifyBrowse','Playlists','ArrowLeft','playlists'):''
  const playableIds=matches.filter(Boolean)
  const actions=local&&songs.length?pill('All','Play all','Play','','primary')+pill('Add','Add all','Plus','all')
    :(playableIds.length?pill('PlayMatches','Play '+playableIds.length+' matches','Play','','primary'):'')+(list&&persistent.length?pill('Import','Import '+persistent.length+' matches','ListPlus'):'')
  const note=n.source==='catalog'&&!['albums','artists'].includes(method)?'<p class="netnotice">Play uses a matching library file. Add a copy if you own the recording.</p>':''
  const summary=list?`<p>${persistent.length} local matches from ${n.rows.length} loaded songs. Import keeps these in playlist order.</p>`:''
  return playableRows+`<section class="netresults"><div class="band"><h2>${esc(title)}</h2><div class="actions">${back}${actions}</div></div>${note}${summary}
  ${local&&n.allFiles?.length?`<div class="netfilter"><label class="search">${icon('Search',16)}<input type="search" id="netFilter" aria-label="Search this folder" value="${esc(n.filter)}" placeholder="Search this folder"></label>${pill('Filter','Find','Search')}${n.filter?ib('netClear','Clear filter','X'):''}</div>`:''}
  ${n.truncated?'<p>Showing the first 500 files and folders.</p>':''}
  ${n.rows.slice(0,n.limit).map((row,i)=>resultRow(row,i,matches[i])).join('')}
  ${n.rows.length>n.limit?pill('Show','Show more','ChevronDown'):''}
  <div role="status"  class="netstatus">${n.loading?(n.cached?'Showing saved results · Updating…':'Loading…'):n.error?(n.cached?'Showing saved results · ':'')+esc(n.error):!n.rows.length?(local?(n.filter?'No matching titles. Clear the filter to see all files.':'No supported audio files in this location.'):'No accessible results. Try another search.'):' '}</div>
  <div class="actions">${n.error?pill('Retry','Try again','RefreshCw'):n.next&&!n.loading?pill('More','Load more','ChevronDown'):''}
</div></section>`
}
export function onlineView(m){
  return `<div class="online"><div class="heading"><h1>Online</h1>${ib('netSettings','Music connections','Settings2','','round')}</div>
    <div class="chips">${Object.entries(names).map(([id,label])=>b('netTab',label,icons[id],'pill '+(n.source===id?'active':'soft'),id,16)).join('')}</div>
    <div class="nethero"><div class="rings" aria-hidden="true">${icon('AudioLines',50)}</div>
      <h2>${n.source==='personal'?'Your online library':n.source==='songs'?'Play in Nova':n.source==='catalog'?'Find music':'Search '+names[n.source]}</h2>
      ${controls()}<p>${description()}</p></div>
    ${connections(m)}${n.source==='songs'?'<div id="playableRows">'+libraryResults(m)+'</div>':results(m)}</div>`
}
function reset(){
  n.serial++
  Object.assign(n,{cursors:new Set(),cached:false,spec:null,limit:100,rows:[],allFiles:null,filter:'',exports:null,next:null,error:'',loading:false,truncated:false})
}
let pollTimer
export function onlineInput(s,m){n.draft=s;librarySearch.limit=20;drawLibrary(m)}
export function onlineController({m,render,modal,go,toast,apply,addTracks,transport,mergeTracks,disconnectTracks}){
  const paint=()=>{
    if(m.page!=='online')return
    const el=document.activeElement,focused=el?.id==='netQuery'?[el.selectionStart,el.selectionEnd]:null
    render()
    if(focused&&$('#netQuery')){
      $('#netQuery').focus({preventScroll:true})
      $('#netQuery').setSelectionRange(...focused)
    }
  }
  let storage
  try{storage=window.localStorage}catch{}
  const guest=discovery(spec=>call(spec.method,spec),{storage,locale:navigator.language})
  function releases(force=false){
    if(!m.settings.chartShelf){guest.pause();m.releases=null;return}
    return guest.refresh(m.settings.market,data=>{
      m.releases=data
      if(m.page==='home')render()
    },force)
  }
  function marketChanged(){
    guest.pause();m.releases=null
    if(n.source==='catalog')reset()
    clearTimeout(suggestionTimer);suggestionId++;m.suggestions=null
  }
  let suggestionTimer,suggestionId=0
  function suggest(){
    clearTimeout(suggestionTimer)
    const id=++suggestionId,q=m.query.trim(),country=m.settings.market
    m.suggestions=null
    if(!m.settings.suggestOnline||q.length<2||q.length>200)return
    const method=({album:'albums',artist:'artists'})[m.field]||'catalog'
    suggestionTimer=setTimeout(async()=>{
      try{
        const page=await guest.request({method,q,country},false,true)
        if(id!==suggestionId||m.page!=='search'||m.query.trim()!==q||!m.settings.suggestOnline)return
        m.suggestions={method,q,rows:page.items.slice(0,4)};render()
      }catch{/* Submitted searches report errors with retry. */}
    },250)
  }
  const tab=key=>{
    reset();n.source=key;n.folders=[]
    if(m.page!=='online')go('online')
    else{render();$('main').scrollTop=0}
  }
  let accountRequest=0
  async function status(){
    const before=n.account
    const id=++accountRequest
    const account=await call('status')
    if(id!==accountRequest)return
    if((n.source==='spotify'||n.source==='youtube')&&before[n.source]&&!account[n.source])reset()
    if(before.google&&!account.google&&n.source==='youtube')reset()
    n.account=account
    clearTimeout(pollTimer)
    if(account.pending||account.googlePending||account.google)pollTimer=setTimeout(()=>status().catch(toast),account.pending||account.googlePending?1200:30000)
    if(before.googlePending&&!account.googlePending)toast(account.google?'Google connected':account.googleIssue||'Sign-in cancelled')
    if(before.pending&&!account.pending)toast(account.spotify?'Spotify connected':account.problem||'Sign-in cancelled')
    if(JSON.stringify(before)!==JSON.stringify(account))paint()
  }
  async function load(spec,more=false){
    const guestPage=guestMethods.has(spec.method)
    if(guestPage)spec={...spec,country:m.settings.market}
    if(more&&(!n.next||n.cursors.has(n.next)))return
    if(!more)reset()
    if(n.loading)return
    n.spec=spec
    const serial=++n.serial
    const cursor=more?n.next:'',request={...spec,cursor}
    delete request.parent
    const cached=guestPage&&!more&&guest.snapshot(request)
    n.cached=Boolean(cached)
    if(cached)appendPage(n,cached.page,spec.method,'')
    n.loading=true;n.error='';paint()
    try{
      const page=await (guestPage?guest.request(request,true):call(spec.method,request))
      if(serial!==n.serial)return
      if(cached)n.rows=[]
      n.cached=false
      appendPage(n,spec.method==='youtube'&&m.settings.musicOnly?{...page,items:musicVideos(page.items)}:page,spec.method,cursor)
      if(spec.method==='personal')n.allFiles=n.rows
      if(spec.method==='serverPage'&&page.items.length)await mergeTracks(page.items)
      if(serial!==n.serial)return
      n.limit=n.rows.length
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
    const active=n.account.lastfm==='ready'&&!track.demo&&!track.remote
    const key=m.state.queue[m.state.index]?.key
    const started=countLast({enabled:active&&m.settings.lastScrobble,playing:data.playing,key,
      duration:data.duration||track.duration,now:performance.now(),time:Math.floor(Date.now()/1000)})
    if(active&&data.playing&&key&&key!==nowKey&&m.settings.lastNow){
      nowKey=key
      call('lastfmNow',{title:track.title,artist:track.artist,album:track.album,time:Math.floor(Date.now()/1000)}).catch(()=>toast('Last.fm now playing unavailable'))
    }
    if(started)call('lastfmListen',{time:started,title:track.title,artist:track.artist,album:track.album}).catch(()=>toast('Last.fm could not save this listen'))
    if(time)call('scrobble',{time,title:track.title,artist:track.artist,album:track.album}).catch(()=>toast('Could not submit this listen to ListenBrainz'))
  }
  async function scan(url,privatePage=null){
    const scanId=++n.scanId
    const stale=()=>scanId!==n.scanId
    n.scan='Connecting…';n.report='';paint()
    try{
      const page=await collectLibrary(url,folder=>privatePage?(folder===url?privatePage:call('serverPage',{source:'webdav',folder})):call('personal',{url:folder}),({done,folders,songs})=>{
        n.scan='Folders '+done+' / '+folders+' · '+songs+' songs'
        if(!stale()&&n.source==='songs')paint()
      },stale)
      if(!page||stale())return
      if(!privatePage)n.root=url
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
  function saveSelection(songs=playable(m)){
    if(n.saving)return toast('Another playlist is being saved')
    const selected=songs.filter(downloadable)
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
    if(m.page!=='online'||n.source!=='songs')tab('songs')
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

  function serverMusic(q=''){
    n.draft=q
    tab('jellyfin')
    return load({method:'serverPage',source:'jellyfin',q,name:q||'All songs'})
  }
  async function everywhere(kind='catalog'){
    n.kind=kind
    const q=n.draft.trim()
    tab('catalog')
    if(!q)return $('#netQuery')?.focus()
    // Both queries are explicit. Failure of a catalog never blocks personal playback.
    const pending=load({method:kind,q})
    const serial=n.serial
    if(kind==='catalog'&&n.account.jellyfin){
      try{
        const page=await call('serverPage',{source:'jellyfin',q})
        if(n.serial===serial&&page.items.length)await mergeTracks(page.items)
      }catch{if(n.serial===serial)toast('Jellyfin search unavailable')}
    }
    await pending
    if(n.serial===serial)paint()
  }
  function sources(){
    const server=(key,name)=>n.account[key]?b('netServerOff','Disconnect '+name,'X','navlink',key):b('netServer',name,'Library','navlink',key)
    modal('Music libraries',server('jellyfin','Jellyfin')+server('webdav','Private WebDAV')+
      b('netSetup','HTTPS folder, M3U or XSPF','FolderPlus','navlink','index')+
      b('scan','Scan music on this device','Folder','navlink')+b('import','Choose audio files','FileMusic','navlink')+
      '<p>Connect only a library you own or can access. Server connections last for this session.</p>')
  }
  async function connectServer(source){
    if(n.connecting)return
    const url=$('#serverUrl').value.trim(),user=$('#serverUser').value.trim(),password=$('#serverPass').value
    $('#serverPass').value=''
    n.connecting=true
    toast('Connecting to your music library…')
    try{
      const page=await call('serverConnect',{source,url,user,password})
      n.account[source]=true
      n.draft=''
      if(source==='webdav'){
        tab('songs')
        await scan('root',page)
      }else{
        tab('jellyfin')
        n.spec={method:'serverPage',source,name:'All songs'}
        n.rows=page.items;n.next=page.next
        await mergeTracks(page.items)
        toast('Jellyfin connected')
      }
      paint()
    }finally{n.connecting=false}
  }
  async function action(act,v){
    switch(act){
      case 'netCurate':return modal('AI music discovery','<p>Send up to 12 song titles and artists, imported artist preferences and a mood to your Nova server and its configured AI provider. No files or account tokens are sent.</p>'+input('curatorHost','Nova server',m.server||'','https://…','url')+input('curatorMood','Mood or activity','','Evening walk')+pill('CurateNow','Send and suggest','Sparkles','','primary'))
      case 'netCurateNow':{
        const query=tasteSummary(m,$('#curatorMood').value)
        const server=$('#curatorHost').value.trim()
        toast('Finding suggestions…')
        m.aiIdeas=await recommend(server,query)
        return modal('Explore suggestions','<p>Choose a suggestion to search the catalog.</p>'+m.aiIdeas.map((q,i)=>b('netIdea',q,'Search','navlink',i)).join(''))
      }
      case 'netIdea':n.draft=m.aiIdeas[v];return everywhere('catalog')
      case 'netVideoLink':return modal('YouTube Music',input('videoInput','Video link or ID','','https://music.youtube.com/watch?v=…')+pill('OpenVideo','Open player','Play','','primary')+pill('OpenMusic','Open in YouTube Music','ArrowUpRight'))
      case 'netVideo':case 'netExternal':case 'netOpenVideo':case 'netOpenMusic':{
        if(m.room)return toast('Leave Listen Together before opening YouTube.')
        const video=videoId(act==='netVideo'||act==='netExternal'?n.rows[v]?.key:$('#videoInput').value)
        if(m.playing)await transport('toggle')
        return native('youtubePlayer',{video,external:act==='netExternal'||act==='netOpenMusic'})
      }
      case 'netGoogle':
        if(android){await native('googleLogin');return status()}
        return modal('Sign in with Google','<p>Use a Google Desktop OAuth client with YouTube Data API v3 enabled. Grant read-only access in your browser for this session. Never enter your Google password here.</p>'+input('googleId','Desktop client ID','','…apps.googleusercontent.com')+input('googleSecret','Desktop client secret, if issued','','','password','autocomplete="off"')+pill('GoogleStart','Continue in browser','ArrowUpRight','','primary'))
      case 'netGoogleStart':{
        const client=$('#googleId').value.trim(),secret=$('#googleSecret').value.trim()
        $('#googleSecret').value=''
        await call('googleLogin',{client,secret});return status()
      }
      case 'netGoogleOff':reset();await call('googleLogout');return status()
      case 'netMine':return load({method:'youtubeMine',name:'My playlists'})
      case 'netLikes':return load({method:'youtubeLikes',name:'Liked videos'})
      case 'netSaveList':return saveSelection(m.lists.main.map(id=>m.get(id)))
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
      case 'netSources':return sources()
      case 'netServerMusic':return serverMusic()
      case 'netServer':return modal(v==='webdav'?'Private WebDAV':'Jellyfin',
        '<div class="netsetup"><p>Use your own trusted HTTPS '+(v==='webdav'?'folder and an app password.':'server and your personal account.')+' Sign-in stays in memory until you disconnect or quit.</p>'+
        input('serverUrl','HTTPS address','','https://…','url','autocomplete="off"')+
        input('serverUser','Username','','','text','autocomplete="off" autocapitalize="none"')+
        input('serverPass','Password','','','password','autocomplete="off"')+
        pill('ServerOn','Sign in','Library',v,'primary')+'</div>')
      case 'netServerOn':return connectServer(v)
      case 'netServerOff':{
        n.scanId++;n.scan='';n.report='';n.account[v]=false
        reset()
        const response=await call('serverDisconnect',{source:v})
        await disconnectTracks(v)
        if(m.page==='online')tab('songs')
        return toast(response.revoked?'Disconnected':'Disconnected locally. Server sign-out could not be confirmed.')
      }
      case 'netUpdate':{
        const result=await call('release')
        const newer=compareVersions(result.tag,'0.4.2')>0
        const address='https://github.com/subish345/nova-rust/releases/tag/'+result.tag
        return modal(newer?'Update available':'Release information','<p>Installed 0.4.2 · GitHub '+esc(result.tag)+'</p><p>'+result.assets.map(esc).join('<br>')+'</p>'+input('releaseUrl','Download page',address,'','text','readonly')+pill('CopyRelease','Copy link','Copy'))
      }
      case 'netCopyRelease':await navigator.clipboard.writeText($('#releaseUrl').value);return toast('Release link copied')
      case 'netFindCopy':{
        const row=n.rows[v]
        return modal('Add a copy','<p>'+esc(row.title)+' · '+esc(row.artist)+'</p><p>Choose a recording you own. Nova checks the artist, title and duration before playing.</p><div class="actions">'+pill('LinkCopy','Choose files','FileMusic',v,'primary')+pill('Sources','Connect library','FolderPlus')+pill('LocalFind','Search my music','Search',v)+(n.account.jellyfin?pill('ServerFind','Search Jellyfin','Library',v):'')+'</div>')
      }
      case 'netServerFind':return serverMusic(n.rows[v].title.slice(0,200))
      case 'netLocalFind':n.draft=n.rows[v].title.slice(0,200);librarySearch.scope='all';return tab('songs')
      case 'netLinkCopy':{
        const row=n.rows[v],files=await native('import')
        if(!files?.length)return
        await mergeTracks(files);paint()
        const t=matcher(files)(row)
        if(t)return transport('play',{ids:[t.id],index:0})
        toast('Files imported. No exact match. Select your copy to play it.')
        return go('detail',{name:'Imported music',ids:files.map(x=>x.id)})
      }
      case 'netHits':{
        const ids=songIndex(m.tracks)(n.spec.q).slice(0,200).map(t=>t.id)
        if(ids.length)return transport('play',{ids,index:Number(v)||0})
        return
      }
      case 'netPlayMatches':{
        const ids=[...new Set(n.rows.map(matcher(m.tracks)).filter(Boolean).map(t=>t.id))]
        if(ids.length)return transport('play',{ids,index:0})
        return
      }
      case 'netParent':{
        const parent=n.spec.parent
        if(parent?.q)n.draft=parent.q
        return load(parent)
      }
      case 'netChartRefresh':return releases(true)
      case 'netRelease':{
        const row=m.releases?.items.find(t=>t.key===v)
        if(!row)return
        n.draft=row.title;n.kind='catalog';tab('catalog')
        return load({method:'trackDetail',key:v,name:row.title})
      }
      case 'netSuggestion':{
        const entry=m.suggestions?.rows[+v]
        if(!entry)return
        const album=entry.kind==='album',artist=entry.kind==='musicArtist'
        n.draft=m.suggestions.q;n.kind=m.suggestions.method;tab('catalog')
        return load({method:album?'albumSongs':artist?'artistSongs':'trackDetail',key:String(entry.key),name:entry.title,parent:{method:n.kind,q:n.draft}})
      }
      case 'netKind':return everywhere(v)
      case 'netMovies':n.draft=m.query.trim().slice(0,200);return everywhere('albums')
      case 'netAlbum':case 'netArtist':{
        const row=n.rows[v],album=act==='netAlbum'
        if(!row)return
        $('main').scrollTop=0
        return load({method:album?'albumSongs':'artistSongs',key:String(album?row.albumKey:row.artistKey),name:album?[row.album,row.released?.slice(0,4)].filter(Boolean).join(' · '):row.artist,parent:n.spec.parent||n.spec})
      }
      case 'netCharts':n.kind='catalog';n.draft='';tab('catalog');return load({method:'charts',name:'Top songs · '+m.settings.market.toUpperCase()})
      case 'netFromSearch':n.draft=m.query.trim().slice(0,200);return everywhere(m.field==='album'?'albums':m.field==='artist'?'artists':'catalog')
      case 'netBrowse':
        n.draft=''
        librarySearch.scope='cloud';librarySearch.limit=20;tab('songs')
        return $('#netQuery')?.focus({preventScroll:true})
      case 'netSpotifyLink':return modal('Spotify playlist',input('spLink','Playlist URL, URI or ID','','https://open.spotify.com/playlist/…')+pill('OpenSpotifyList','Find matching songs','ListMusic','','primary'))
      case 'netOpenSpotifyList':return load({method:'playlist',playlist:spotifyPlaylist($('#spLink').value),name:'Spotify playlist'})
      case 'netLast':return modal('Connect Last.fm','<p>Use your own Last.fm API application. Approval opens Last.fm in your browser. The API credentials and authorization last for this session. Once approved, Nova shares the artist, title, album and time for local music. You can configure this in Settings.</p>'+
        input('lastKey','API key','','','password','autocomplete="off"')+input('lastSecret','Shared secret','','','password','autocomplete="off"')+
        pill('LastStart','Approve on Last.fm','ArrowUpRight','','primary'))
      case 'netLastStart':{
        const key=$('#lastKey').value.trim(),secret=$('#lastSecret').value.trim()
        $('#lastKey').value='';$('#lastSecret').value=''
        await call('lastfmStart',{key,secret});await status()
        return action('netSettings')
      }
      case 'netLastFinish':
        await call('lastfmFinish');await status()
        return toast('Last.fm connected')
      case 'netLastStop':
        await call('lastfmStop');nowKey='';countLast({enabled:false});await status()
        return toast('Last.fm disconnected')
      case 'netSettings':return modal('Music connections',
        (n.account.lastfm==='pending'?b('netLastFinish','Finish Last.fm sign-in','Check','navlink'):'')+
        (n.account.lastfm?b('netLastStop',n.account.lastfm==='pending'?'Cancel Last.fm sign-in':'Disconnect Last.fm','X','navlink'):b('netLast','Connect Last.fm','AudioLines','navlink'))+pill('Sources','My music servers','Library')+ ['spotify','youtube','personal','listenbrainz'].map(key=>{
        if(key==='youtube')return b('netTab','YouTube and Google','Radio','navlink','youtube')
        if(key==='listenbrainz')return b(n.account.listenbrainz?'netDisconnect':'netSetup',n.account.listenbrainz?'Disconnect ListenBrainz':'Connect ListenBrainz','AudioLines','navlink',key)
        const on=n.account[key]||(key==='spotify'&&n.account.pending)
        return b(on?'netDisconnect':'netSetup',on?(key==='youtube'?'Remove YouTube key':'Disconnect Spotify'):key==='personal'?'Connect my files':'Connect '+names[key],icons[key],'navlink',key)
      }).join('')+'<p>Connections last for this app session. Spotify and Last.fm authorization use your browser.</p>')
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
        if(n.source==='songs'||n.source==='catalog')return everywhere(n.source==='songs'?'catalog':n.kind)
        if(n.source==='jellyfin')return serverMusic(n.draft.trim())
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
      case 'netSpotifyBrowse':return load({method:v,name:v==='liked'?'Liked Songs':'Playlists'})
      case 'netFolder':{
        const row=n.rows[v]
        if(n.spec.method==='export'){
          n.spec={method:'exportTracks',name:row.title};n.limit=100;n.rows=n.exports[v].rows
          return paint()
        }
        if(row.playlist&&n.source==='youtube')return load({method:'youtubePlaylist',playlist:row.key,name:row.title,parent:n.spec})
        if(row.playlist)return load({method:'playlist',playlist:row.key,name:row.title})
        n.folders.push(n.spec)
        return load({method:'personal',url:row.url,name:row.title})
      }
      case 'netUp':return load(n.folders.pop())
      case 'netRetry':return load(n.spec,Boolean(!n.cached&&n.next))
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
  return {action,status,tick,releases,marketChanged,suggest}
}
