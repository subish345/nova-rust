import test from 'node:test'
import assert from 'node:assert/strict'
import {station} from '../stations.js'
import {demo} from '../model.js'
const m={tracks:[...demo,{id:'net',remote:true},{id:'cloud',remote:true},{id:'download',savedFrom:'cloud'}],
  settings:{},state:{counts:{'nova-1':12},history:['nova-1'],likes:['nova-3'],dislikes:['nova-5']}}
test('discovery separates local and remote tracks and respects exclusions',()=>{
  assert.deepEqual(station(m,'air'),['net'])
  const daily=station(m,'daily')
  assert.equal(daily.length,6)
  assert.ok(daily.includes('download')&&!daily.includes('net')&&!daily.includes('nova-5'))
  assert.deepEqual(daily,station(m,'daily'))
  assert.deepEqual(station(m,'repeat').sort(),['nova-1','nova-3'])
  assert.ok(!station(m,'fresh').includes('nova-1'))
})
test('song radio starts from a related genre and avoids repeats',()=>{
  const seed={id:'seed',genre:'Garage'}
  const ids=station({...m,tracks:[seed,...m.tracks],settings:{freshPicks:true}},'radio',seed)
  assert.equal(ids[0],'nova-2')
  assert.ok(!ids.includes('seed')&&!ids.includes('nova-1')&&!ids.includes('net'))
})

import {importTaste} from '../stations.js'
test('only artist affinity is imported and early skips lower affinity',()=>{
 const p=importTaste(JSON.stringify({app:'nikomusic',secret:'abc',listening:[{tracks:[
  {artist:'  Hana MOSS ',plays:3,src:'secret'},{artist:'Hana Moss',plays:4},{artist:'Skipped',plays:1,earlySkips:2}
 ]}]}))
 assert.deepEqual(p,[['hana moss',6]])
 assert.throws(()=>importTaste('{"app":"other"}'))
})
import {keepLyrics,cachedLyrics} from '../translation.js'
test('saved translations are scoped by language and invalidated by edited lyrics',()=>{
 let store=''
 globalThis.localStorage={getItem:()=>store,setItem:(_,data)=>{store=data}}
 try{
  const track={id:'x',lyrics:'test'}
  assert.ok(keepLyrics(track,'en',[{main:'test'}]))
  assert.equal(cachedLyrics(track,'en')[0].main,'test')
  assert.equal(cachedLyrics(track,'ta'),null)
  assert.equal(cachedLyrics({...track,lyrics:'edited'},'en'),null)
 }finally{delete globalThis.localStorage}
})

test('desktop home, station, player and sound settings render actionable controls',async()=>{
 globalThis.window={}
 const {content}=await import('../views.js')
 const {defaults}=await import('../model.js')
 const model={...m,current:demo[0],mix:0,settings:{...defaults,onlineShelf:false},picks:['nova-1'],page:'home',status:{},limit:100,lines:[],get:id=>m.tracks.find(t=>t.id===id)}
 const home=content(model)
 assert.match(home,/Made for you/)
 assert.match(home,/data-val="daily:0"/)
 assert.match(home,/Recently played/)
 model.page='detail'
 model.detail={name:'Daily discovery',ids:model.lists.daily,station:true}
 model.state={...m.state,playlists:[],queue:[],index:-1}
 assert.match(content(model),/Save as playlist/)
 model.page='settings'
 assert.match(content(model),/Import listening preferences/)
 model.page='sound'
 assert.match(content(model),/AutoMix/)
 model.page='player'
 assert.match(content(model),/Song radio/)
})

import {coverHue} from '../appearance.js'
test('cover color ignores neutral and transparent pixels',()=>{
 assert.equal(coverHue([255,255,255,255,255,0,0,0,0,255,0,255]),120)
 assert.equal(coverHue([10,10,10,255]),264)
})

import {tasteSummary,recommend} from '../stations.js'
import {videoId} from '../youtube.js'
test('direct video links retain only the ID',()=>{
 for(const link of ['https://music.youtube.com/watch?v=abcdefghijk&list=test','https://youtu.be/abcdefghijk','abcdefghijk'])assert.equal(videoId(link),'abcdefghijk')
 for(const bad of ['https://youtube.com.evil.invalid/watch?v=abcdefghijk','javascript:alert(1)','https://youtu.be/ab','https://youtube.com/watch?v=abcdefghijk%22'])assert.throws(()=>videoId(bad))
})
test('recommendations share only the requested fields and deduplicate suggestions',async()=>{
 const profile=tasteSummary({...m,picks:[],get:id=>({...demo.find(t=>t.id===id),secret:'never'})},'relax')
 assert.ok(!JSON.stringify(profile).includes('never'))
 const suggestions=await recommend('https://nova.invalid',profile,async(url,options)=>{
   assert.equal(url,'https://nova.invalid/api/ai/recommend')
   assert.equal(options.credentials,'omit')
   return {ok:true,json:async()=>({enabled:true,queries:['Rain','Rain'],artists:['Clouds']})}
 })
 assert.deepEqual(suggestions,['Rain','Clouds'])
 await assert.rejects(recommend('http://example.com',profile))
})
