import {test} from 'node:test'
import assert from 'node:assert/strict'
import {discovery,guestKey,appendPage,latest} from '../discovery.js'

const old={key:101,title:'ஒன்று',released:'2025-01-01'}
const single={key:'102',title:'പുതിയത്',released:'2025-02-01'}
const query={method:'catalog',country:'in',q:'പുതിയത്'}
const memory=()=>{
  const data=new Map()
  return {setItem:(k,v)=>data.set(k,v),getItem:k=>data.get(k)}
}

test('guest query scope includes original script, market, locale, filter and cursor',()=>{
  assert.equal(guestKey({...query,q:'  नया   गीत '}),guestKey({...query,q:'नया गीत'}))
  for(const extra of [{q:'பாடல்'},{country:'us'},{locale:'ta'},{method:'albums'},{cursor:'15'}])
    assert.notEqual(guestKey(query),guestKey({...query,...extra}))
  assert.throws(()=>discovery(()=>{}).request({method:'liked'}))
})
test('fresh search can find a single before the shelf changes',async()=>{
  let charts=[old],hits=[old],time=5,shelf,calls=0
  const api=discovery(async spec=>{calls++;return {items:[...(spec.method==='charts'?charts:hits)]}},{clock:()=>time})
  const show=s=>{shelf=s}
  await api.refresh('in',show)
  await api.request(query)
  hits.push(single)
  assert.equal((await api.request(query)).items.length,1)
  assert.equal((await api.request(query,true)).items.length,2)
  await api.refresh('in',show)
  assert.equal(calls,3)
  assert.equal(shelf.items.length,1)
  charts=[old,single,{...single,key:102}]
  time+=1800001
  await api.refresh('in',show)
  assert.deepEqual(shelf.items.map(r=>r.key),['102','101'])
  assert.equal(shelf.time,time)
})
test('offline restart retains release order and last success without private fields',async()=>{
  const storage=memory()
  await discovery(async()=>({items:[{...old,src:'private'}]}),{storage,clock:()=>30}).refresh('in',()=>{})
  let stale
  const app=discovery(async()=>{throw Error('offline')},{storage,clock:()=>2000000})
  await app.refresh('in',s=>{stale=s})
  assert.equal(stale.time,30)
  assert.equal(stale.error,'offline')
  assert.equal(stale.items[0].src,undefined)
  await app.refresh('gb',s=>{stale=s})
  assert.deepEqual(stale.items,[])
})
test('parallel refreshes join and a late region response is ignored',async()=>{
  let resolve,calls=0,view
  const wait=new Promise(ok=>{resolve=ok})
  const api=discovery(async({country})=>{calls++;return country==='in'?wait:{items:[single]}})
  const show=s=>{view=s}
  const pending=api.refresh('in',show)
  await api.refresh('in',show,true)
  await api.refresh('us',show,true)
  resolve({items:[old]})
  await pending
  assert.equal(calls,2)
  assert.equal(view.country,'us')
  assert.equal(view.items[0].key,'102')
})
test('duplicate pages and repeated cursors stop while original playlist repeats survive',()=>{
  const rows={rows:[],cursors:new Set()}
  appendPage(rows,{items:[old,old],next:'a'},'catalog','')
  appendPage(rows,{items:[single],next:'b'},'catalog','a')
  appendPage(rows,{items:[single,old],next:'a'},'catalog','b')
  assert.equal(rows.next,null)
  assert.equal(rows.rows.length,2)
  appendPage(rows,{items:[old,old]},'playlist','')
  assert.equal(rows.rows.length,4)
  assert.deepEqual(latest([{key:3,title:'bad',released:'broken'}]),[])
})
test('concurrent public lookups join and cache evicts the oldest query',async()=>{
  let calls=0
  const api=discovery(async()=>{calls++;return {items:[single]}})
  await Promise.all([api.request(query),api.request(query,true)])
  assert.equal(calls,1)
  for(let i=0;i<32;i++)await api.request({...query,q:'More '+i})
  assert.equal(api.snapshot(query),undefined)
})
test('suggestions are bounded without blocking deliberate searches',async()=>{
  let now=1
  const api=discovery(async()=>({items:[old]}),{clock:()=>now})
  for(let i=0;i<10;i++)await api.request({...query,q:'movie '+i},false,true)
  await assert.rejects(api.request(query,false,true))
  assert.equal((await api.request(query,true)).items[0].key,101)
  now+=60001
  await api.request({...query,q:'new film'},false,true)
})
