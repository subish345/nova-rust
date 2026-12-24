// Both hosts expose exactly one request boundary. The engine is stateless so
// its actions must be serialized across taps and platform media callbacks.
export const android = Boolean(window.NovaNative)
let serial=0
const pending=new Map()
window.novaReply=(id,data,error)=>{
  const request=pending.get(id)
  if(!request)return
  pending.delete(id)
  error?request.reject(new Error(error)):request.resolve(data)
}
export function native(op,params={}){
  const args={...params,op}
  if(android)return new Promise((resolve,reject)=>{
    const id=++serial
    pending.set(id,{resolve,reject})
    window.NovaNative.request(JSON.stringify({...args,id}))
  })
  return window.__TAURI__.core.invoke('request',{args})
}
export async function engine(input){
  const result=JSON.parse(await native('engine',{input:JSON.stringify(input)}))
  if(result.error) throw new Error(result.error)
  return result
}
