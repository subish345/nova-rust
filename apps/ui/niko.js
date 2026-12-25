import {languages} from './translation.js'

// Only the v1 preference names below cross the migration boundary. No source
// addresses, account credentials, local paths, cookies or history are imported.
const flags={
  autoplay:'autoplay',swipe_to_play_next:'swipeNext',show_queue_history:'queueHistory',
  dont_repeat_suggestions:'freshPicks',prefer_music_only:'musicOnly',hide_volume_bar:'hideVolume',
  hide_status_bar_in_player:'hideStatus',show_listen_together_button:'showRoom',
  stop_on_task_removed:'stopRemoved',skip_silence:'skipSilence',wifi_only_downloads:'wifiOnly',
  show_nerd_stats:'showFormat',show_total_duration:'totalTime',spatial_audio:'spatial',
  glass_performance:'softGlass',show_daily_discovery_home:'daily',synced_lyrics:'lyricsSync',
  lyrics_blur:'lyricsBlur',full_bleed_artwork:'fullBleed',sleep_timer_fade_out:'timerFade',
  hide_home_moods:'!moods',hide_top_picks:'!quick',hide_recents:'!recent',
  hide_lyrics_preview:'!previewLyrics',reduce_animation:'!motion'
}
export function nikoPrefs(raw){
  if(typeof raw!=='string'||raw.length>8*1024*1024)throw Error('Choose a Niko Music JSON backup up to 8 MiB')
  const data=JSON.parse(raw.replace(/^\uFEFF/,''))
  if(data?.app!=='nikomusic'||(data.version??1)!==1||!data.settings||Array.isArray(data.settings))
    throw Error('Choose a Niko Music v1 backup')
  const next={}
  for(const [name,p] of Object.entries(data.settings)){
    if(typeof p?.value!=='string')continue
    const val=p.value
    if(p.type==='bool'&&['true','false'].includes(val)){
      const enabled=val==='true'
      if(name==='liquid_glass')next.surface=enabled?'glass':'classic'
      if(!Object.hasOwn(flags,name))continue
      const field=flags[name]
      if(field.startsWith('!'))next[field.slice(1)]=!enabled
      else next[field]=enabled
    }
    if(p.type==='string'){
      if(name==='theme_mode'&&['LIGHT','DARK','SYSTEM'].includes(val))next.theme=val.toLowerCase()
      if(name==='translation_language'&&Object.hasOwn(languages,val))next.language=val
      if(name==='equalizer_bands'){
        const bands=val.split(',').map(Number)
        if(bands.length===5&&bands.every(x=>Number.isFinite(x)&&Math.abs(x)<=12))next.gains=bands
      }
    }
    if(!['float','int'].includes(p.type)||!val.trim()||!Number.isFinite(+val))continue
    if(name==='playback_speed'&&+val>=.5&&+val<=2)next.speed=+val
    if(name==='crossfade_seconds'&&+val>=0&&+val<=12)next.crossfade=+val
    if(name==='lyrics_offset_ms'&&Math.abs(+val)<=5000)next.offset=Math.round(+val)
  }
  if(!Object.keys(next).length)throw Error('No compatible preferences found')
  return next
}

export function spotifyPlaylist(value){
  const raw=value.trim(),pattern=/^[A-Za-z0-9]{22}$/
  let id=raw.startsWith('spotify:playlist:')?raw.slice(17):raw
  if(!pattern.test(id)){
    try{
      const url=new URL(raw)
      id=url.protocol==='https:'&&url.hostname==='open.spotify.com'&&!url.username&&!url.password?
        url.pathname.match(/^\/(?:intl-[a-z-]+\/)?playlist\/([A-Za-z0-9]{22})\/?$/i)?.[1]:''
    }catch{id=''}
  }
  if(!pattern.test(id))throw Error('Enter a Spotify playlist link, URI or ID')
  return id
}

export const moods={
  Relax:/ambient|chill|downtempo|nocturne|adagio|lento|calm|slow|lullaby/i,
  Focus:/piano|classical|instrumental|quartet|carnatic|lo.fi/i,
  Energy:/dance|garage|house|allegro|rock|techno|synthwave|ragtime/i,
  Vintage:/jazz|blues|early recordings|ragtime|opera/i,
  Vocals:/indian vocals|opera|vocal|soul|r&b|pop/i
}

export function moodTracks(tracks,mood,dislikes=[]){
  const rule=moods[mood]
  if(!rule)return []
  const blocked=new Set(dislikes)
  const eligible=tracks.filter(t=>!blocked.has(t.id)&&rule.test([t.title,t.genre,t.album].join(' ')))
  const seen=new Set(),top=[],rest=[]
  for(const t of eligible){
    const group=t.artist||t.album
    if(seen.has(group))rest.push(t.id)
    else {top.push(t.id);seen.add(group)}
  }
  return top.concat(rest)
}

export function musicVideos(items){
  const extra=/\b(official (?:music )?video|teaser|trailer|behind the scenes|making of|interview|reaction|podcast|shorts|tutorial)\b/i
  return items.filter(t=>!extra.test(t.title)).sort((a,b)=>Number(/ - Topic$/.test(b.artist))-Number(/ - Topic$/.test(a.artist)))
}
