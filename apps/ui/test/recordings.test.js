import {test} from 'node:test'
import assert from 'node:assert/strict'
import {recordings,offlineCopy,playableQueue} from '../recordings.js'
import {songIndex} from '../playable.js'
import {forEngine} from '../model.js'

test('every built-in stream points to a distinct Commons MP3 and has searchable metadata',()=>{
  const all=recordings
  assert.equal(all.length,313)
  for(const key of ['page','id','src'])assert.equal(new Set(all.map(t=>t[key])).size,all.length)
  for(const t of all){
    assert.ok(t.remote&&t.publicDomain&&t.artist&&t.title&&t.album&&t.duration>0)
    assert.equal(t.id,'net-pd-'+t.page)
    assert.match(t.src,/^https:\/\/upload\.wikimedia\.org\/wikipedia\/commons\/transcoded\/[^?#]+\.(flac|ogg)\.mp3$/)
  }
  assert.ok(forEngine(all).every(t=>!t.src))
})
test('in-app search resolves a ready-to-play song from composer, title and folded accents',()=>{
  const search=songIndex(recordings)
  assert.equal(search('grieg mountain king','cloud')[0].title,'In the Hall of the Mountain King')
  assert.ok(search('dvorak').length>0)
  assert.equal(search('chopin nocturne frank levy')[0].id,'net-pd-155173375')
  assert.equal(search('chopin','device').length,0)
  assert.equal(search('wikimedia').length,0)
})
test('queue uses the saved file offline without changing the selected stream or losing metadata',()=>{
  const [a,b]=recordings
  const file=offlineCopy({id:'offline',src:'local.mp3'},a)
  const tracks=[a,b,file],byId=new Map(tracks.map(t=>[t.id,t]))
  const [first,second]=playableQueue([{id:a.id},{id:b.id}],tracks,byId)
  assert.equal(first.src,file.src)
  assert.equal(first.id,a.id)
  assert.equal(file.artist,a.artist)
  assert.equal(second.src,b.src)
  assert.ok(!JSON.stringify(file).includes('https:'))
  assert.equal(playableQueue([{id:a.id}],[a,b],byId)[0].src,a.src)
})
