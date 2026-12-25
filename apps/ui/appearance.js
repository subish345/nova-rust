import {languages} from './translation.js'
import {markets} from './library-tools.js'
export const looks={theme:'dark',surface:'classic',accent:'violet',font:'nova',compact:false,
  fullBleed:false,motion:true,softGlass:false,playerStyle:'artwork',hideVolume:false,showRoom:false,
  hideStatus:false,showFormat:false,lyricsBlur:false,lyricsSize:'normal',lyricsAlign:'left',lyricsSync:true,offset:0}
export const options={
  market:markets,language:languages,
  theme:{system:'System',dark:'Dark',light:'Light'},
  surface:{classic:'Classic',glass:'Glass',black:'Black',ash:'Ash'},
  accent:{violet:'Violet',mint:'Green',iris:'Lilac',silver:'Silver'},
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
