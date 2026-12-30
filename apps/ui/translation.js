export const languages={en:'English',ml:'Malayalam',hi:'Hindi',ta:'Tamil',te:'Telugu',kn:'Kannada',bn:'Bengali',mr:'Marathi',ur:'Urdu',ar:'Arabic',zh:'Chinese',ja:'Japanese',ko:'Korean',fr:'French',de:'German',es:'Spanish',pt:'Portuguese',it:'Italian',nl:'Dutch',tr:'Turkish',ru:'Russian',he:'Hebrew',id:'Indonesian',vi:'Vietnamese',th:'Thai'}
export function batches(lines){
  const result=[]
  let group=[],length=0
  for(const [i,line] of lines.entries())for(const [key,text] of [['main',line.text],['background',line.background?.text]]){
    if(!text?.trim()||text.trim()==='♪')continue
    const size=[...text].length
    if(size>3500)throw Error('A lyric line exceeds 3,500 characters')
    if(length+size>3500||group.length>=80){result.push(group);group=[];length=0}
    group.push({i,key,text});length+=size
  }
  if(group.length)result.push(group)
  return result
}
export async function translate(lines,request,active){
  const groups=batches(lines),out=lines.map(()=>({}))
  let next=0,failed=false
  async function worker(){
    while(active()&&!failed&&next<groups.length){
      const batch=groups[next++]
      try{
        const response=await request(batch.map(t=>t.text))
        if(!active())return
        if(!Array.isArray(response)||response.length!==batch.length||response.some(t=>typeof t!=='string'||!t.trim()||t.length>12000))
          throw Error('Incomplete translation. The original lyrics are unchanged.')
        batch.forEach(({i,key},j)=>{out[i][key]=response[j]})
      }catch(error){failed=true;throw error}
    }
  }
  await Promise.all([worker(),worker()])
  return active()?out:null
}

// A small, local-only cache. The key omits the translation server address.
// Exact text matching invalidates a translation if a lyric file changes.
export function cachedLyrics(track,language){
  try{
    const entry=JSON.parse(localStorage.getItem('nova.translated.v1')||'[]').find(x=>x.id===track.id&&x.language===language&&x.source===track.lyrics)
    if(Array.isArray(entry?.lines))return entry.lines
  }catch{}
  return null
}
export function keepLyrics(track,language,lines){
  try{
    const entries=JSON.parse(localStorage.getItem('nova.translated.v1')||'[]')
      .filter(x=>x.id!==track.id||x.language!==language).slice(0,19)
    entries.unshift({id:track.id,source:track.lyrics,language,lines})
    while(entries.length&&JSON.stringify(entries).length>1000000)entries.pop()
    localStorage.setItem('nova.translated.v1',JSON.stringify(entries))
    return !!entries.length
  }catch{return false}
}
