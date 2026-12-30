import {deviceMarket} from './library-tools.js'
import {looks} from './appearance.js'
export const demo=[
  ['Soft Bloom','Ivy North','Downtempo',74],
  ['In Motion','Kaia Vale','Garage',60],
  ['Blue Hour','Westline','Synthwave',72],
  ['Liquid Form','Arc Theory','House',61],
  ['Undertow','Hana Moss','Ambient',61],
  ['Sun Drift','Luca Day','Jazz',66]
].map(([title,artist,genre,duration],i)=>({
  title,artist,genre,duration,album:'Nova Sessions',format:'MP3',
  id:'nova-'+(i+1),art:'demo/'+(i+1)+'.jpg',src:'demo/'+(i+1)+'.mp3',demo:true
}))
const ids=demo.map(t=>t.id)
export const mixes=[
  {name:'After Hours',description:'Dreamy synths, deep grooves and late-night beats.',art:'demo/hero.jpg',ids:[ids[2],ids[1],ids[3],ids[0],ids[5],ids[4]]},
  {name:'Slow Current',description:'A quieter mix of soft keys and warm textures.',art:demo[4].art,ids:[ids[4],ids[5],ids[0]]},
  {name:'In Transit',description:'Pulse, bass and a little forward motion.',art:demo[1].art,ids:[ids[1],ids[3],ids[2]]}
]
export const defaults={name:'',language:'en',market:deviceMarket(globalThis.navigator?.language),skipSilence:false,volume:.65,speed:1,gains:[0,0,0,0,0],crossfade:0,automix:false,autoLyrics:false,cacheLyrics:false,spatial:false,autoplay:true,moods:true,swipeNext:true,queueHistory:true,totalTime:true,freshPicks:false,musicOnly:true,previewLyrics:true,timerFade:true,lastNow:true,lastScrobble:true,...looks,searches:[],landing:'home',sort:'added',featured:true,chartShelf:true,archiveSearch:true,autoSearch:true,ytGuest:true,appleGuest:true,spotifyPublic:true,smartMix:true,onlineShelf:true,quick:true,recent:true,daily:true,saveQueries:true,wifiRate:'0',cellRate:'0',wifiOnly:true,stopRemoved:false}
export const presets={Flat:[0,0,0,0,0],Bass:[6,3,0,0,1],Vocal:[-3,-1,4,3,0],Bright:[-1,0,1,3,5],Warm:[3,2,1,-1,-2]}
export const clock=s=>Math.floor((s||0)/60)+':'+String(Math.floor((s||0)%60)).padStart(2,'0')
export const html=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'})[c])
export const esc=html
export function cleanLink(s) {
  let u
  try{u=new URL(s)}catch{throw Error('Enter a direct HTTPS audio link')}
  if(u.protocol!=='https:'||u.username||u.password)throw Error('Use a public HTTPS link without credentials')
  return u.href
}
export function initialQueue(){
  return {queue:mixes[0].ids.map((id,i)=>({id,key:'q'+(i+1)})),index:0}
}
export function forEngine(tracks){
  const saved=new Set(tracks.filter(t=>!t.remote&&t.savedFrom).map(t=>t.savedFrom))
  return tracks.map(({id,title,artist,album,genre,duration,remote})=>({
    id,title,artist,album,genre,duration,remote:Boolean(remote)&&!saved.has(id)
  }))
}
export function publicTrack(t){
  // Never send a path, URL or image to the room server.
  let hash=0
  for(const c of (t.title+'|'+t.artist).trim().toLowerCase())hash=(Math.imul(hash,31)+c.charCodeAt(0))|0
  return {videoId:t.demo?t.id:'n'+(hash>>>0).toString(36),title:t.title.slice(0,100),artist:t.artist.slice(0,100),durationMs:Math.round(t.duration*1000)}
}
export function match(t,tracks){
  return tracks.find(s=>publicTrack(s).videoId===t.videoId&&s.title.slice(0,100).toLowerCase()===t.title.toLowerCase()&&s.artist.slice(0,100).toLowerCase()===t.artist.toLowerCase()&&(!t.durationMs||Math.abs(s.duration*1000-t.durationMs)<4000))
}
export function timeLine(lines,ms){
  let lo=0,hi=lines.length
  while(lo<hi){const mid=(lo+hi)>>1;if(lines[mid].ms<=ms)lo=mid+1;else hi=mid}
  return lo-1
}
