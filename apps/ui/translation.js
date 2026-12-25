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
