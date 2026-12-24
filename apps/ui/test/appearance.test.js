import test from 'node:test'
import assert from 'node:assert/strict'
import {defaults,demo} from '../model.js'
import {looks,options,ordered,applyLook} from '../appearance.js'

test('style preferences migrate, follow the system and reset independently',()=>{
  const flags=new Set()
  global.document={body:{dataset:{},classList:{toggle:(k,v)=>v?flags.add(k):flags.delete(k)}},querySelector:()=>({})}
  const settings={...defaults,theme:'system',surface:'glass',accent:'mint',volume:0.2}
  assert.equal(applyLook(settings,true),true)
  assert.equal(document.body.dataset.surface,'glass')
  assert.equal(applyLook(settings,false),false)
  Object.assign(settings,looks)
  assert.equal(settings.volume,0.2)
  for(const key of Object.keys(options))assert.ok(Object.hasOwn(options[key],settings[key]))
})
test('song order never changes the original library',()=>{
  const first=demo[0]
  assert.equal(ordered(demo,'plays',{[demo[4].id]:15})[0],demo[4])
  assert.equal(ordered(demo,'title',{})[0].title,'Blue Hour')
  assert.equal(demo[0],first)
})
