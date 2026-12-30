import {test} from 'node:test'
import assert from 'node:assert/strict'
import {songIndex,collectLibrary} from '../playable.js'

const file={id:'a',remote:true,artist:'Björk',title:'Demo',album:'Live',src:'https://files.test/1.mp3'}
test('direct search ranks copies, filters sources and never matches private URLs',()=>{
  const lookup=songIndex([{id:'b',title:'Demo Two',artist:'A'},file,{id:'c',artist:'लेखक',title:'गीत'}])
  assert.deepEqual(lookup('bjork demo live'),[file])
  assert.deepEqual(lookup('demo','cloud'),[file])
  assert.equal(lookup('demo','device')[0].id,'b')
  assert.equal(lookup('गीत')[0].id,'c')
  assert.equal(lookup('files.test').length,0)
})
test('folder scan tolerates cycles, duplicates and inaccessible subfolders',async()=>{
  const folder=url=>({url,folder:true})
  const list=async url=>{
    if(url==='locked')throw Error()
    return {items:url==='root'?[folder('one'),folder('locked'),file]:[folder('root'),file]}
  }
  const result=await collectLibrary('root',list,()=>{},()=>false)
  assert.deepEqual(result,{songs:[file],skipped:1,limited:false})
  assert.equal(await collectLibrary('root',list,()=>{},()=>true),null)
})
test('scan discards a response when cancelled and limits requests',async()=>{
  let stop=false
  const late=await collectLibrary('a',async()=>{stop=true;return {items:[file]}},()=>{},()=>stop)
  assert.equal(late,null)
  let i=0
  const result=await collectLibrary('a',async()=>({items:[{folder:true,url:String(i++)}]}),()=>{},()=>false)
  assert.equal(i,80)
  assert.ok(result.limited)
})
import {downloadQueue} from '../playable.js'
test('offline save reuses downloads, preserves order and never persists a link',async()=>{
  const a={...file,id:'net-first'},b={...file,id:'net-second'}
  const cache=[]
  const run=fn=>downloadQueue([a,a,b,{...a,remote:false}],cache,fn,t=>cache.push(t),()=>{},()=>false)
  let calls=0
  const partial=await run(async t=>{
    calls++
    if(t===b)throw Error('Disconnected')
    return {id:'saved',src:'/local/audio'}
  })
  assert.deepEqual(partial,{ids:['saved','saved'],reason:'Disconnected'})
  const result=await run(async()=>{calls++;return {id:'second',src:'local'}})
  assert.deepEqual(result.ids,['saved','saved','second'])
  assert.equal(calls,3)
  assert.ok(!JSON.stringify(cache).includes('files.test'))
})
