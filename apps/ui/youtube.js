export function videoId(input){
  const raw=String(input??'').trim()
  const valid=/^[A-Za-z0-9_-]{11}$/
  if(valid.test(raw))return raw
  try{
    const u=new URL(raw)
    if(u.protocol==='https:'&&!u.username&&!u.password&&!u.port){
      const id=u.hostname==='youtu.be'?u.pathname.slice(1):
        ['youtube.com','music.youtube.com','www.youtube.com','m.youtube.com'].includes(u.hostname)?
        u.pathname==='/watch'?u.searchParams.get('v'):u.pathname.match(/^\/(?:shorts|embed|live)\/([\w-]+)$/)?.[1]:''
      if(id&&valid.test(id))return id
    }
  }catch{}
  throw Error('Enter a YouTube Music or YouTube video link.')
}
