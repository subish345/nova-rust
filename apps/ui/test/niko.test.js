import test from 'node:test'
import assert from 'node:assert/strict'
import {nikoPrefs,moods,moodTracks,spotifyPlaylist,musicVideos} from '../niko.js'
import {recordings} from '../recordings.js'
const backup=settings=>JSON.stringify({app:'nikomusic',version:1,settings})
const bool=value=>({type:'bool',value:String(value)})
const str=value=>({type:'string',value})

test('Niko backup only maps supported preferences',()=>{
  assert.deepEqual(nikoPrefs(backup({autoplay:bool(false),theme_mode:str('SYSTEM'),liquid_glass:bool(true),
    hide_home_moods:bool(true),hide_recents:bool(false),reduce_animation:bool(true),skip_silence:bool(true),
    equalizer_bands:str('1,0,-2,0,5'),playback_speed:{type:'float',value:'1.25'},
    lastfm_session:str('example'),cookie:str('example'),name:str('example'),server:str('https://example.org'),
    token:str('example'),lastScrobble:bool(true),constructor:bool(true)})),
  {autoplay:false,theme:'system',surface:'glass',moods:false,recent:true,motion:false,skipSilence:true,gains:[1,0,-2,0,5],speed:1.25})
})
test('malformed, wrong-version and unrecognized settings do not change the player',()=>{
  for(const raw of ['','{}',backup({autoplay:bool(true)}).replace('"version":1','"version":2'),
    backup({autoplay:str('false'),theme_mode:str('unknown'),equalizer_bands:str('0,100,0,0,0'),
      playback_speed:{type:'float',value:'Infinity'},lyrics_offset_ms:{type:'int',value:'7000'}})]){
    assert.throws(()=>nikoPrefs(raw))
  }
})
test('Spotify links and URIs resolve to a playlist ID, never a destination URL',()=>{
  const id='Abc1234567890123456789'
  for(const link of [id,'spotify:playlist:'+id,'https://open.spotify.com/intl-in/playlist/'+id+'?si=a'])assert.equal(spotifyPlaylist(link),id)
  for(const link of ['https://example.org/playlist/'+id,'https://open.spotify.com/track/'+id,'file:///playlist/'+id,'short'])assert.throws(()=>spotifyPlaylist(link))
})
test('moods work without an account, rotate artists and respect exclusions',()=>{
  for(const mood of Object.keys(moods))assert.ok(moodTracks(recordings,mood).length,mood)
  const rows=['one','one','two','three'].map((artist,id)=>({artist,id,genre:'Blues'}))
  assert.deepEqual(moodTracks(rows,'Vintage',[3]),[0,2,1])
})
test('audio preference promotes topic channels and removes video extras',()=>{
  const rows=[{title:'Studio audio'},{title:'Trailer'},{title:'Single',artist:'Test - Topic'},{title:'Official Music Video'}]
  assert.deepEqual(musicVideos(rows),[rows[2],rows[0]])
})
