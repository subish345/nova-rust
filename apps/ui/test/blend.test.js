import test from 'node:test'
import assert from 'node:assert/strict'
import {createBlend,feedClient,mixRows,personalMix} from '../blend.js'
import {parseInvite} from '../party.js'
const song={title:'പാട്ട്',provider:'ytMusic',kind:'song',key:'a'}
const settings={ytGuest:true,appleGuest:true,spotifyPublic:true,market:'in',autoSearch:true}
function subject(call){
  const m={query:'first',page:'search',settings:{...settings}}
  const app=createBlend({m,call,account:()=>({}),render(){}})
  return {m,app}
}
test('guest search needs no credentials and never contacts providers in device mode',async()=>{
  const logs=[]
  const {m,app}=subject(async(method,p)=>{logs.push([method,p]);return {items:[]}})
  m.scope='device'
  await app.search(true)
  assert.equal(logs.length,0)
  m.scope='all'
  await app.search(true)
  assert.deepEqual(logs.map(x=>x[0]),['ytSearch','catalog'])
  for(const [,p] of logs)assert.deepEqual(Object.keys(p).sort(),['country','date','q'])
})
test('late replies cannot overwrite an active query',async()=>{
  let release
  const hold=new Promise(r=>{release=r})
  const {m,app}=subject(async(method,p)=>{if(p.q==='first')await hold;return {items:[{...song,title:p.q}]}})
  const first=app.search(true)
  m.query='second'
  await app.search(true)
  release()
  await first
  assert.equal(m.blend.pages.yt[0].title,'second')
})
test('temporary error gets one retry and denied request gets none',async()=>{
  let tries=0
  const api=feedClient(async()=>{tries++;throw Error('timeout')},{wait:async()=>{}})
  await assert.rejects(api.get('ytSearch',{}))
  assert.equal(tries,2)
  const restricted=feedClient(async()=>{tries++;throw Error('Access denied')})
  await assert.rejects(restricted.get('ytSearch',{}))
  assert.equal(tries,3)
})
test('search collapses duplicate IDs without losing playlists or distinct versions',()=>{
  const playlist={...song,kind:'playlist'}
  assert.equal(mixRows([[song,song,playlist,{...song,key:'b',title:'Live'}]]).length,3)
  assert.deepEqual(mixRows([[song,playlist]],'playlist'),[playlist])
})
test('playlist links open public metadata without leaking the pasted URL to other catalogs',async()=>{
  const {m,app}=subject(()=>{throw Error('unexpected request')})
  m.query='https://open.spotify.com/playlist/37i9dQZEVXbMDoHDwVN2tF?si=test'
  await app.search(true)
  assert.equal(m.blend.pages.lists[0].key,'37i9dQZEVXbMDoHDwVN2tF')
  assert.deepEqual(m.blend.errors,[])
})
test('recommendations learn local preferences and never offer blocked songs',()=>{
  const tracks=['A','B','C'].map((id,i)=>({id,artist:id,genre:i===1?'Piano':'Folk'}))
  const state={likes:['B'],dislikes:['C'],counts:{B:18}}
  assert.deepEqual(personalMix(tracks,state,'day'),['B','A'])
})
test('invites unpack server and code but reject credentials and insecure remote hosts',()=>{
  assert.deepEqual(parseInvite('https://music.example/invite/AB12cd'),{server:'https://music.example',code:'AB12CD'})
  for(const url of ['http://music.example/invite/ABC123','https://a:b@music.example/invite/ABC123','https://music.example/invite/ABC123?token=x'])assert.throws(()=>parseInvite(url))
})
