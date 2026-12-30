import test from 'node:test'
import assert from 'node:assert/strict'
import {demo,clock,html,cleanLink,mixes,initialQueue,forEngine,publicTrack,match,timeLine} from '../model.js'
import {readFileSync} from 'node:fs'

test('all samples have bundled artwork, audio and a playable queue',()=>{
  for(const t of demo) for(const path of [t.src,t.art]){
    const file=readFileSync(new URL('../public/'+path,import.meta.url))
    assert.ok(file.length>40000)
  }
  assert.equal(new Set(initialQueue().queue.map(t=>t.key)).size,demo.length)
  for(const mix of mixes) assert.ok(mix.ids.every(id=>demo.some(t=>t.id===id)))
})

test('room metadata excludes private data and mismatched recordings',()=>{
  const t={...demo[0],demo:false,src:'/private/file.flac',id:'local-only',lyrics:'text'}
  const wire=publicTrack(t)
  assert.deepEqual(Object.keys(wire).sort(),['artist','durationMs','title','videoId'])
  assert.equal(match(wire,[t]),t)
  assert.equal(match(wire,[{...t,duration:t.duration+12}]),undefined)
  assert.equal(match(wire,[{...t,title:'Other'}]),undefined)
  assert.equal(forEngine([t])[0].src,undefined)
})
test('rejects non-HTTPS and credential-bearing media URLs',()=>{
  for(const bad of ['file:///music','http://music.test','javascript:void(0)','https://user@music.test']) assert.throws(()=>cleanLink(bad))
  assert.equal(cleanLink('https://music.test/t.mp3'),'https://music.test/t.mp3')
  assert.equal(html('<b>&"'),'&lt;b&gt;&amp;&quot;')
})
test('line lookup handles seeking backwards and exact boundaries',()=>{
  const lines=[{ms:500},{ms:1100},{ms:4100}]
  assert.deepEqual([0,1100,5100,1020].map(t=>timeLine(lines,t)),[-1,1,2,0])
  assert.equal(clock(72.3),'1:12')
})
