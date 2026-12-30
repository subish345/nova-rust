export function distinctTracks(tracks){
  const saved=new Set(tracks.filter(t=>t.savedFrom&&!t.remote).map(t=>t.savedFrom))
  return tracks.filter(t=>!t.remote||!saved.has(t.id))
}
export const downloadable=t=>t.remote&&t.canDownload!==false&&t.id.startsWith('net-')
export const markets={us:'United States',in:'India',gb:'United Kingdom',ae:'UAE',ca:'Canada',au:'Australia',de:'Germany',fr:'France',jp:'Japan',kr:'South Korea',br:'Brazil',mx:'Mexico',es:'Spain',it:'Italy',sg:'Singapore',id:'Indonesia',za:'South Africa',nz:'New Zealand',tw:'Taiwan',sa:'Saudi Arabia',ng:'Nigeria',ph:'Philippines'}
export function deviceMarket(language){
  try{const key=new Intl.Locale(language).region?.toLowerCase();return key in markets?key:'us'}catch{return 'us'}
}
export function compareVersions(remote,installed){
  function version(s){
    const m=/^v?(\d+)\.(\d+)\.(\d+)(?:-beta(\d+))?$/.exec(s)
    if(!m)throw Error('Invalid release version')
    return [...m.slice(1,4).map(Number),m[4]?Number(m[4]):Infinity]
  }
  const a=version(remote),b=version(installed)
  for(let i=0;i<a.length;i++)if(a[i]!==b[i])return a[i]>b[i]?1:-1
  return 0
}
export function rankings(tracks,counts,field){
  const totals=new Map()
  for(const t of distinctTracks(tracks)){
    if(!t[field])continue
    const weight=(counts[t.id]||0)+(t.savedFrom?counts[t.savedFrom]||0:0)
    if(weight>0)totals.set(t[field],(totals.get(t[field])||0)+weight)
  }
  return [...totals].sort((a,b)=>b[1]-a[1]).slice(0,8)
}
