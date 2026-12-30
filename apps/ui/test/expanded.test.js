import test from 'node:test'
import assert from 'node:assert/strict'
import {distinctTracks,downloadable,deviceMarket,compareVersions,rankings} from '../library-tools.js'
import {batches,translate} from '../translation.js'
import {recordTime,replay,portableState} from '../listening.js'
import {songIndex,downloadQueue} from '../playable.js'

const src={id:'net-jellyfin-test',provider:'jellyfin',remote:true,title:'Zinc',artist:'A',src:'https://library.nova.invalid/jellyfin/t.mp3'}
const file={id:'copy',artist:'A',title:'Zinc',savedFrom:src.id,src:'local'}
test('a saved song appears once, with distinct online and device filters',()=>{
 const search=songIndex([src,file])
 assert.deepEqual(search('zinc'),[file])
 assert.deepEqual(search('zinc','device'),[file])
 assert.deepEqual(search('zinc','cloud'),[src])
 assert.deepEqual(distinctTracks([src,file]),[file])
 assert.deepEqual(rankings([src,file],{copy:2,[src.id]:3},'artist'),[['A',5]])
})
test('server download policy prevents both bulk and individual downloads',async()=>{
 const song={...src,canDownload:false}
 assert.equal(downloadable(song),false)
 const result=await downloadQueue([song],[],assert.fail,assert.fail,assert.fail,()=>false)
 assert.deepEqual(result,{ids:[],reason:''})
})
test('offline replacement retains duplicate queue entries and playlist order on disconnect',()=>{
 const state={queue:[{id:src.id,key:'a'},{id:src.id,key:'b'}],likes:[src.id,file.id],dislikes:[],history:[src.id],
 playlists:[{tracks:[src.id,'other',src.id]}],counts:{[src.id]:7,copy:3},listenedMs:{[src.id]:100}}
 const saved=portableState(state,[src,file])
 assert.deepEqual(saved.likes,['copy'])
 assert.deepEqual(saved.queue,[{id:'copy',key:'a'},{id:'copy',key:'b'}])
 assert.deepEqual(saved.playlists[0].tracks,['copy','other','copy'])
 assert.equal(saved.counts.copy,10)
 assert.equal(state.queue[0].id,src.id)
})
test('catalog market and beta release ordering',()=>{
 assert.equal(deviceMarket('ml-IN'),'in')
 assert.equal(deviceMarket('en-US'),'us')
 assert.equal(deviceMarket('invalid!'),'us')
 assert.equal(compareVersions('v0.4.0','0.4.0-beta2'),1)
 assert.equal(compareVersions('v0.4.0-beta2','0.4.0-beta11'),-1)
 assert.equal(compareVersions('v0.4.0','0.4.0'),0)
 assert.throws(()=>compareVersions('v0.4.0/extra','0.4.0'))
})
test('replay counts actual listening time and separates months and years',()=>{
 const stats={}
 for(const [year,month] of [[2024,11],[2025,0],[2026,0],[2026,3]])recordTime(stats,'copy',40000,new Date(year,month,1))
 assert.equal(stats[2024],undefined)
 const info=replay(2026,stats,new Map([['copy',file]]))
 assert.equal(info.months[3],40000)
 assert.equal(info.months[0],40000)
 assert.equal(info.song,'Zinc')
 assert.equal(info.top,'A')
 assert.ok(!JSON.stringify(stats).includes('Zinc'))
})
test('translation preserves pauses, instrumental labels and independent backing lines',async()=>{
 const lines=[{text:''},{text:'A',background:{text:'B'}},{text:'♪'},{text:'C'}]
 assert.deepEqual(await translate(lines,async q=>q.map(x=>x.toLowerCase()),()=>true),
 [{},{main:'a',background:'b'},{},{main:'c'}])
 assert.equal(batches([{text:'a'.repeat(3500)},{text:'b'}]).length,2)
 await assert.rejects(translate(lines,async()=>['missing'],()=>true),/Incomplete/)
})
test('translation limits concurrency and discards stale responses',async()=>{
 let count=0,max=0,active=true
 const lines=Array.from({length:220},()=>({text:'a'}))
 await translate(lines,async q=>{max=Math.max(max,++count);await new Promise(r=>setTimeout(r,1));count--;return q},()=>active)
 assert.equal(max,2)
 assert.equal(await translate(lines,async q=>{active=false;return q},()=>active),null)
})
