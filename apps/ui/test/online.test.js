import test from 'node:test'
import assert from 'node:assert/strict'
import {matcher} from '../matching.js'
const track={title:'Blue Hour',artist:'Ivy North',duration:205,album:'Sessions',id:'one'}
test('online matches require artist, title and a compatible duration',()=>{
  const find=matcher([track])
  assert.equal(find({title:'Blue—Hour',artist:'IVY NORTH',ms:205300}),track)
  assert.equal(find({title:'Ivy North - Blue Hour',artist:'Ivy North - Topic'}),track)
  for(const change of [{ms:214000},{title:'Blue Hour (Live)'},{artist:'North'},{artist:'Ivy North, Westline'},{artist:''}]){
    assert.equal(find({...track,...change}),undefined)
  }
})
test('matches keep writing systems, credits, and alternate albums distinct',()=>{
  const local={title:'नील',artist:'A, B',duration:200}
  const alt={...track,id:'two',album:'Other'}
  const find=matcher([track,alt,local])
  assert.equal(find({title:'नील (feat. B)',artist:'A'}),local)
  assert.equal(find({title:'नीला',artist:'A, B'}),undefined)
  assert.equal(find({...track,album:undefined}),undefined)
  assert.equal(find(track),track)
  assert.equal(find(alt),alt)
})

import {spotifyLists,youtubeList} from '../matching.js'
test('Spotify import preserves duplicates, skips podcasts and strips unrelated fields',()=>{
  const track={trackName:'Song',artistName:'Band',albumName:'One',trackUri:'spotify:track:abcdefghijklmnopqrstuv',secret:'omitted'}
  const lists=spotifyLists(JSON.stringify({playlists:[{name:'Faves',items:[{track},{episode:{}},{track}]}],tracks:[{track:'Song',artist:'Band'}]}))
  assert.equal(lists[0].rows.length,2)
  assert.equal(lists[0].rows[0].key,'abcdefghijklmnopqrstuv')
  assert.equal(lists[1].title,'Liked Songs')
  assert.equal(lists[1].rows[0].artist,'Band')
  assert.ok(!JSON.stringify(lists).includes('omitted'))
  assert.throws(()=>spotifyLists('{"playlists":[]}'))
})
test('only the playlist ID from a recognized YouTube link is used',()=>{
  assert.equal(youtubeList('https://music.youtube.com/playlist?list=PL_test-1234&si=ignored'),'PL_test-1234')
  assert.throws(()=>youtubeList('https://example.org/?list=PL_test-1234'))
  assert.throws(()=>youtubeList('short'))
})

import {listenCounter} from '../matching.js'
test('scrobbles count active time once per occurrence and stop on disconnect',()=>{
  const count=listenCounter()
  let now=0
  const tick=p=>count({enabled:true,playing:true,key:'q1',duration:30,now:now+=1000,time:100+now/1000,...p})
  for(let i=0;i<20;i++)assert.equal(tick({enabled:false}),undefined)
  for(let i=0;i<9;i++)assert.equal(tick(),undefined)
  tick({playing:false})
  now+=60000
  for(let i=0;i<7;i++)assert.equal(tick(),undefined)
  assert.equal(tick(),121)
  assert.equal(tick(),undefined)
  assert.equal(tick({key:'q2'}),undefined)
  for(let i=0;i<20;i++)assert.equal(tick({key:'q2',duration:29}),undefined)
})
