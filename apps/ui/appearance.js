import {languages} from './translation.js'
import {markets} from './library-tools.js'
export const looks={theme:'dark',surface:'classic',accent:'violet',font:'nova',compact:false,
  fullBleed:false,motion:true,softGlass:false,playerStyle:'artwork',hideVolume:false,showRoom:false,
  hideStatus:false,showFormat:false,lyricsBlur:false,lyricsSize:'normal',lyricsAlign:'left',lyricsSync:true,offset:0}
const quality={'0':'Automatic','96000':'96 kbps','160000':'160 kbps','256000':'256 kbps','320000':'320 kbps'}
export const options={
  wifiRate:quality,cellRate:quality,
  market:markets,language:languages,
  theme:{system:'System',dark:'Dark',light:'Light'},
  surface:{classic:'Classic',glass:'Glass',black:'Black',ash:'Ash'},
  accent:{violet:'Violet',mint:'Green',iris:'Lilac',silver:'Silver',art:'Artwork'},
  font:{nova:'Manrope',system:'System',serif:'Serif'},
  playerStyle:{artwork:'Artwork',disc:'Record',plain:'Minimal'},
  lyricsSize:{small:'Small',normal:'Medium',large:'Large'},
  lyricsAlign:{left:'Left',center:'Center',right:'Right'},
  landing:{home:'Home',online:'Online',library:'Library',liked:'Liked songs'},
  sort:{added:'Added',title:'Title',artist:'Artist',album:'Album',plays:'Most played'}
}
export function ordered(tracks,sort,counts){
  if(!sort||sort==='added')return tracks
  const byTitle=(a,b)=>a.title.localeCompare(b.title)
  return tracks.slice().sort((a,b)=>sort==='plays'?(counts[b.id]||0)-(counts[a.id]||0)||byTitle(a,b):
    String(a[sort]||'').localeCompare(String(b[sort]||''),undefined,{numeric:true})||byTitle(a,b))
}
export function applyLook(p,systemLight){
  const body=document.body
  const light=p.theme==='light'||(p.theme==='system'&&systemLight)
  body.classList.toggle('light',light)
  for(const key of ['surface','accent','font','playerStyle','lyricsSize','lyricsAlign'])body.dataset[key]=p[key]
  for(const key of ['swipeNext','fullBleed','compact','softGlass','hideVolume','lyricsBlur'])body.classList.toggle(key,Boolean(p[key]))
  body.classList.toggle('still',!p.motion)
  document.querySelector('meta[name="theme-color"]').content=light?'#faf9fc':p.surface==='black'?'#000000':'#0f0f12'
  return light
}

// Choose a dominant chromatic hue from the current embedded artwork. The
// foreground and surface lightness stay independent of the image brightness.
export function coverHue(rgba){
  const votes=Array(24).fill(0)
  for(let i=0;i<rgba.length;i+=4){
    const r=rgba[i],g=rgba[i+1],b=rgba[i+2]
    const hi=Math.max(r,g,b),delta=hi-Math.min(r,g,b)
    if(rgba[i+3]<160||delta<22||hi<45)continue
    const sector=hi===r?(g-b)/delta:hi===g?2+(b-r)/delta:4+(r-g)/delta
    votes[Math.round((sector+6)*4)%24]+=delta
  }
  const max=Math.max(...votes)
  return max?votes.indexOf(max)*15:264
}
let lastArt
export function colorFromCover(track,enabled){
  const src=enabled?track?.art:null
  if(lastArt===src)return
  lastArt=src
  document.body.style.removeProperty('--cover-hue')
  if(!src||!/^data:image\/|^demo\//.test(src))return
  const img=new Image()
  img.onload=()=>{
    if(lastArt!==src)return
    const canvas=document.createElement('canvas')
    canvas.width=canvas.height=24
    const ctx=canvas.getContext('2d')
    if(!ctx)return
    ctx.drawImage(img,0,0,24,24)
    document.body.style.setProperty('--cover-hue',String(coverHue(ctx.getImageData(0,0,24,24).data)))
  }
  img.src=src
}
