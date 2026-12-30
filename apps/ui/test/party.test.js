import test from 'node:test'
import assert from 'node:assert/strict'
import {spawn} from 'node:child_process'
import {setTimeout as sleep} from 'node:timers/promises'
import {Party, RoomClock} from '../party.js'

async function waitFor(test) {
    const deadline = performance.now() + 3000
    while (!test()) {
        if (performance.now() > deadline) throw Error('Timed out waiting for room state')
        await sleep(10)
    }
}

function participant() {
    const view = {errors:[], played:[]}
    view.client = new Party({
        onChange(party, you) { Object.assign(view, { party, you }) },
        onError(error) { view.errors.push(error) },
        onPlayback(...args) { view.played.push(args) }
    })
    return view
}

test('clock keeps the smallest nonnegative RTT sample', () => {
    const clock = new RoomClock(1234)
    assert.equal(clock.sample(100, 200, 600), true)
    assert.equal(clock.offset, 450)
    assert.equal(clock.sample(201, 205, 700), true)
    assert.equal(clock.sample(220, 230, 400), false)
    assert.equal(clock.sample(240, 239, 300), false)
    assert.equal(clock.offset, 497)
})

test('rejects invalid endpoints and missing room identity locally', async () => {
    const {client, errors} = participant()
    for (const url of ['http://example.invalid', 'http://127.0.0.2', 'https://user@example.invalid',
            'https://example.invalid/jam', 'https://example.invalid?test=1', 'ftp://localhost', '']) {
        assert.equal(await client.create(url, 'Nova'), null)
    }
    assert.equal(await client.join('https://example.invalid', 'Nova', 'bad'), null)
    assert.equal(await client.create('https://example.invalid', '  '), null)
    assert.equal(client.connected, false)
    assert.equal(client.command('play'), false)
    assert.equal(errors.length, 9)
})

test('requests an independent queue on mismatch, drops stale state, never persists tokens', async t => {
    const previous = {WebSocket, fetch}
    const sent = []
    const saved = new Map()
    const oldStorage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage')
    const credentials = {code:'AAA111', token:'1'.repeat(48)}
    const track = {videoId:'Song', title:'Song',artist:'Band',durationMs:60000}
    const message = (type, rest) => ({data:JSON.stringify({type, serverMs:0, ...rest})})
    let ws
    globalThis.fetch = async () => Response.json(credentials)
    Object.defineProperty(globalThis,'localStorage',{configurable:true,value:{
        getItem:key => saved.get(key), setItem:(key, value) => saved.set(key, value)
    }})
    globalThis.WebSocket = class {
        static OPEN = 1
        readyState = 1
        protocol = 'nova.v1'
        constructor(path, protocols) {
            assert.equal(path, 'wss://example.invalid/ws/parties/AAA111')
            assert.deepEqual(protocols, ['nova.v1','nova.token.' + credentials.token])
            ws = this
            queueMicrotask(() => this.onmessage(message('welcome', {
                you:{memberId:'1', isHost:true},
                party:{code:'AAA111',members:[{memberId:'1', displayName:'J'}],queue:{seq:0,index:-1,items:[]},
                    playback:{seq:0, queueSeq:0, queueIndex:-1, track:null}}
            })))
        }
        send(data) { sent.push(JSON.parse(data)) }
        close() { this.readyState = 3 }
    }
    const {client, played} = participant()
    t.after(async () => {
        await client.leave()
        Object.assign(globalThis, previous)
        if (oldStorage) Object.defineProperty(globalThis,'localStorage',oldStorage)
        else delete globalThis.localStorage
    })
    await client.create('https://example.invalid', 'J')
    assert.ok(client.connected)
    const state = {seq:3,queueSeq:2,queueIndex:0,track,isPlaying:false,positionMs:10,anchorMs:0}
    ws.onmessage(message('state',{playback:state}))
    assert.equal(sent.at(-1).type,'syncQueue')
    ws.onmessage(message('state',{playback:{...state,seq:1,queueSeq:0}}))
    ws.onmessage(message('queue',{queue:{seq:2,index:0,items:[track]}}))
    ws.onmessage(message('state',{playback:{...state,positionMs:40}}))
    ws.onmessage(message('state',{playback:{...state,seq:2,positionMs:60}}))
    await sleep(30)
    assert.deepEqual(played, [[track,10,false,[track],0]])
    assert.ok(!JSON.stringify([...saved]).includes(credentials.token))
    assert.ok(!JSON.stringify([...saved]).includes('example.invalid'))
    assert.ok(!JSON.stringify(client).includes(credentials.token))
})

test('two clients sync against the Rust binary', { skip: !process.env.NOVA_SERVER_BIN, timeout:15000 }, async t => {
    const child = spawn(process.env.NOVA_SERVER_BIN, [], {
        env:{PORT:'0',JAM_BIND:'127.0.0.1',JAM_ALLOWED_ORIGINS:'tauri://localhost',PATH:process.env.PATH},
        stdio:['ignore','pipe','inherit']
    })
    const a = participant(), b = participant()
    t.after(async () => {
        try { await Promise.all([a.client.leave(), b.client.leave()]) } finally { child.kill() }
    })
    const url = await new Promise((resolve,reject) => {
        child.once('error',reject)
        child.once('exit', () => reject(Error('Server stopped before binding')))
        child.stdout.once('data', line => resolve('http://' + line.toString().trim().split(' ').pop()))
    })
    const party = await a.client.create(url,'Alice')
    assert.ok(party, a.errors.join(', '))
    assert.equal(a.client.invite, url + '/invite/' + party.code)
    assert.ok(a.you.isHost)
    const joined = await b.client.join(url,'Ben',party.code.toLowerCase().split('').join(' '))
    assert.ok(joined,b.errors.join(', '))
    await waitFor(() => a.party.members.length === 2 && a.party.members[1].connected)
    assert.equal(b.you.isHost, false)
    const queue = [{videoId:'one',durationMs:100000}, {videoId:'two',durationMs:90000}]
    const start = performance.now()
    assert.ok(a.client.command('setQueue',{queue,queueIndex:0,isPlaying:true,positionMs:1000}))
    await waitFor(() => a.played.length && b.played.length)
    assert.ok(performance.now() - start >= 280)
    for (const view of [a,b]) {
        const [track,ms,playing,items,index] = view.played[0]
        assert.equal(track.videoId,'one')
        assert.ok(ms >= 1000 && ms < 1500)
        assert.equal(playing,true)
        assert.equal(items.length,2)
        assert.equal(index,0)
    }
    assert.ok(b.client.command('pause',{positionMs:1800}))
    await waitFor(() => a.played.at(-1)[1] === 1800 && !b.played.at(-1)[2])
    assert.ok(a.client.command('setHostOnlyControl',{enabled:true}))
    await waitFor(() => b.party.hostOnlyControl)
    assert.equal(b.client.command('play'),false)
    assert.match(b.errors[0],/host/)
    assert.ok(a.client.command('kick',{memberId:b.you.memberId}))
    await waitFor(() => !b.client.connected && a.party.members.length === 1)
    assert.equal(await b.client.join(url,'Ben',party.code),null)
    assert.match(b.errors.at(-1), /24 hours/)
    await a.client.leave()
    assert.equal(a.client.connected,false)
    assert.equal(a.client.invite,'')
    assert.deepEqual(a.errors,[])
})
