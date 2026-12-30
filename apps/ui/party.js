// REST establishes a membership. The bearer only lives in the active session,
// and the server returns nova.v1 alone in its WebSocket handshake.
const now = () => Math.round(performance.now())
const randomId = () => Array.from(crypto.getRandomValues(new Uint8Array(16)),
    byte => byte.toString(16).padStart(2, '0')).join('')
const noop = () => {}

export function parseInvite(raw){
    let url
    try{url=new URL(raw)}catch{throw Error('Invalid room invite')}
    const path=url.pathname.match(/^\/invite\/([A-Z0-9]{6})\/?$/i)
    if(!path||url.search||url.hash||url.username||url.password)throw Error('Invalid room invite')
    return {server:endpoint(url.origin),code:path[1].toUpperCase()}
}

function endpoint(raw) {
    let url
    try { url = new URL(raw) } catch { throw Error('Enter a valid HTTPS server address.') }
    const loopback = url.protocol === 'http:' && url.hostname === '127.0.0.1'
    if ((!loopback && url.protocol !== 'https:') || url.username || url.password ||
            url.search || url.hash || url.pathname !== '/') {
        throw Error('Enter the HTTPS origin of your Listen Together server.')
    }
    return url.origin
}

const stored = {
    get(key) { try { return localStorage.getItem(key) } catch { return null } },
    set(key, value) { try { localStorage.setItem(key, value) } catch { /* session only */ } }
}

// Use a separate random identity on each server. Keep the address itself
// out of web storage, even in hosts without the Web Crypto digest API.
async function serverKey(url) {
    if (!globalThis.crypto?.subtle) return null
    const data = new TextEncoder().encode(url)
    const bytes = new Uint8Array(await crypto.subtle.digest('SHA-256', data))
    return 'nova.room.' + Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
}

function memberId(key) {
    const id = key && stored.get(key)
    if (id && /^[a-f0-9]{32}$/.test(id)) return id
    const value = randomId()
    if (key) stored.set(key, value)
    return value
}

async function post(url, fields, token) {
    const controller = new AbortController()
    const timeout = setTimeout(() => controller.abort(), 10000)
    try {
        const response = await fetch(url, {
            method: 'POST', signal: controller.signal, credentials: 'omit', redirect: 'error',
            headers: token ? { Authorization: 'Bearer ' + token } : { 'Content-Type': 'application/json' },
            body: fields ? JSON.stringify(fields) : undefined
        })
        const value = await response.json().catch(() => null)
        if (!response.ok) throw Error(value?.message || 'The server rejected this request.')
        return value
    } finally { clearTimeout(timeout) }
}

function release(session) {
    return post(session.url + '/api/parties/' + session.code + '/leave', null, session.token)
}

const counter = n => Number.isSafeInteger(n) && n >= 0
const validTrack = t => typeof t?.videoId === 'string' && typeof t.title === 'string' &&
    typeof t.artist === 'string' && (t.durationMs == null || counter(t.durationMs))
const validQueue = q => counter(q?.seq) && Array.isArray(q.items) && q.items.length <= 251 &&
    q.items.every(validTrack)
const validState = p => counter(p?.seq) && counter(p.queueSeq) && Number.isSafeInteger(p.queueIndex) &&
    (p.track === null || (validTrack(p.track) && counter(p.positionMs) && counter(p.anchorMs) &&
        typeof p.isPlaying === 'boolean'))
const validMembers = list => Array.isArray(list) && list.length <= 10 && list.every(m =>
    typeof m?.displayName === 'string' && typeof m.memberId === 'string')

// The local time base is monotonic. All application messages use integer ms.
export class RoomClock {
    constructor(serverMs) {
        this.offset = serverMs - now()
        this.best = Infinity
    }
    sample(sent, received, serverMs) {
        const rtt = received - sent
        if (rtt < 0 || rtt >= this.best) return false
        this.best = rtt
        this.offset = serverMs - (received + sent) / 2
        return true
    }
    time() { return now() + this.offset }
}

export class Party {
    #session = null
    #opening = false
    #blocked = new Map()
    #generation = 0
    constructor({onChange = noop, onPlayback = noop, onError = noop} = {}) {
        this.onChange = onChange
        this.onPlayback = onPlayback
        this.onError = onError
    }

    get connected() {
        const s = this.#session
        return !!s && s.ready && s.socket?.readyState === WebSocket.OPEN
    }
    get invite() {
        const s = this.#session
        return s ? s.url + '/invite/' + s.code : ''
    }

    async create(url, name) { return this.#start(url, name, null) }
    async join(url, name, code) { return this.#start(url, name, String(code || '')) }

    async #start(raw, name, code) {
        if (this.#opening || this.#session) {
            this.onError('Leave the current room before joining another.')
            return null
        }
        const generation = ++this.#generation
        this.#opening = true
        try {
            const url = endpoint(raw)
            const displayName = String(name || '').trim()
            if (!displayName) throw Error('Enter your display name.')
            const key = await serverKey(url)
            if (generation !== this.#generation) return null
            if (code !== null) {
                code = code.toUpperCase().replace(/[\s-]/g, '').replace(/O/g, '0').replace(/[IL]/g, '1')
                if (!/^[A-Z0-9]{6}$/.test(code)) throw Error('Enter a six-character room code.')
                const until = this.#blocked.get(url + code) || (key && stored.get(key + '.' + code))
                if (Number(until) > Date.now()) throw Error('This room is unavailable for 24 hours after leaving.')
            }
            const id = {
                displayName, userId: memberId(key && key + '.user'),
                deviceId: memberId(key && key + '.device')
            }
            const reply = await post(url + '/api/parties' + (code ? '/' + code + '/join' : ''), id)
            if (!/^[A-Z0-9]{6}$/.test(reply?.code) || !/^[a-f0-9]{48}$/.test(reply?.token)) {
                throw Error('Unexpected response from the room server.')
            }
            const session = { url, key, code: reply.code, token: reply.token, ready: false, attempts: 0 }
            if (generation !== this.#generation) {
                release(session).catch(noop)
                return null
            }
            this.#session = session
            return await new Promise((resolve, reject) => {
                session.result = { resolve, reject }
                this.#connect(session)
            })
        } catch (error) {
            if (generation === this.#generation) {
                const session = this.#session
                if (session) {
                    this.#reset(session)
                    release(session).catch(noop)
                }
                this.onError(error.message || 'Unable to connect to the room.')
            }
            return null
        } finally {
            if (generation === this.#generation) this.#opening = false
        }
    }

    #connect(s) {
        const path = s.url.replace(/^http/, 'ws') + '/ws/parties/' + s.code
        const ws = new WebSocket(path, ['nova.v1', 'nova.token.' + s.token])
        s.socket = ws
        s.handshake = setTimeout(() => ws.close(), 8000)
        ws.onmessage = event => {
            if (this.#session !== s || ws !== s.socket) return
            let frame
            try { frame = JSON.parse(event.data) } catch { return }
            if (frame?.type === 'welcome') {
                if (s.ready || ws.protocol !== 'nova.v1' || frame.party?.code !== s.code ||
                        !counter(frame.serverMs) || !validMembers(frame.party.members) ||
                        !validState(frame.party.playback) || !validQueue(frame.party.queue) ||
                        !frame.party.members.some(m => m.memberId === frame.you?.memberId)) {
                    ws.close()
                    return
                }
                clearTimeout(s.handshake)
                s.clock = new RoomClock(frame.serverMs)
                s.party = frame.party
                s.you = frame.you
                s.ready = true
                s.attempts = 0
                s.seq = -1
                s.queue = frame.party.queue
                s.pending = null
                s.lastFrame = now()
                const ping = () => {
                    s.sent = now()
                    this.#send({type:'ping', clientMs:s.sent})
                }
                ping()
                s.second = setTimeout(ping, 500)
                s.heartbeat = setInterval(() => {
                    if (now() - s.lastFrame > 65000) ws.close()
                    else ping()
                }, 20000)
                this.#state(s, s.party.playback)
                s.result?.resolve(s.party)
                s.result = null
                return
            }
            if (!s.ready || !frame) return
            s.lastFrame = now()
            switch (frame.type) {
                case 'state':
                    if (!validState(frame.playback)) break
                    this.#state(s, frame.playback)
                    break
                case 'queue':
                    if (!validQueue(frame.queue) || frame.queue.seq < s.queue.seq) break
                    s.queue = frame.queue
                    if (s.pending?.queueSeq === s.queue.seq) this.#state(s, s.pending)
                    break
                case 'pong':
                    if (counter(frame.serverMs) && frame.clientMs === s.sent && s.clock.sample(s.sent, now(), frame.serverMs)
                            && s.scheduled) this.#schedule(s)
                    break
                case 'members':
                    if (!validMembers(frame.members)) break
                    s.party = {...s.party, members:frame.members, maxMembers:frame.maxMembers,
                        hostOnlyControl:frame.hostOnlyControl}
                    s.you = frame.members.find(m => m.memberId === s.you.memberId) || s.you
                    this.onChange(s.party, s.you)
                    break
                case 'error':
                    this.onError(frame.message || 'The server rejected this action.')
                    break
                case 'bye':
                    this.#block(s)
                    this.#reset(s)
                    if (frame.reason === 'kicked') this.onError('The host removed you from the room.')
                    break
            }
        }
        ws.onclose = () => {
            if (this.#session !== s || ws !== s.socket) return
            this.#stopTimers(s)
            s.ready = false
            if (s.result) {
                s.result.reject(Error('Cannot open the room. Check the server origin allowlist and connection.'))
                return
            }
            if (s.attempts >= 5) {
                this.#reset(s)
                this.onError('Connection lost. Join the room again to reconnect.')
                return
            }
            this.onChange(s.party, s.you)
            s.retry = setTimeout(() => this.#connect(s), 500 * (2 ** s.attempts++))
        }
    }

    #state(s, playback) {
        if (playback.seq <= s.seq || playback.seq < (s.pending?.seq ?? -1)) return
        if (playback.queueSeq !== s.queue.seq) {
            if (playback.queueSeq > s.queue.seq) {
                clearTimeout(s.scheduled)
                s.scheduled = null
                s.pending = playback
                this.#send({type:'syncQueue'})
            }
            return
        }
        s.pending = null
        s.seq = playback.seq
        s.party = {...s.party, playback, queue:s.queue}
        this.onChange(s.party, s.you)
        this.#schedule(s)
    }

    #schedule(s) {
        clearTimeout(s.scheduled)
        const {playback:p, queue} = s.party
        if (!p.track) return
        let delay = p.isPlaying ? Math.max(0, p.anchorMs - s.clock.time()) : 0
        // Wait briefly for a ping sample when attaching to an existing room.
        if (p.isPlaying && !Number.isFinite(s.clock.best)) delay = Math.max(delay, 150)
        s.scheduled = setTimeout(() => {
            s.scheduled = null
            if (this.#session !== s || p.seq !== s.seq) return
            const elapsed = p.isPlaying ? Math.max(0, s.clock.time() - p.anchorMs) : 0
            const ms = Math.min(p.track.durationMs || Infinity, p.positionMs + elapsed)
            this.onPlayback(p.track, Math.round(ms), p.isPlaying, queue.items, p.queueIndex)
        }, delay)
    }

    #send(frame) {
        if (!this.connected) return false
        try {
            const data = JSON.stringify(frame)
            if (new TextEncoder().encode(data).length > 16384) {
                this.onError('Reduce the number of tracks in this request.')
                return false
            }
            this.#session.socket.send(data)
            return true
        } catch { return false }
    }

    command(action, fields = {}) {
        if (!this.connected) return false
        const s = this.#session
        if (!s.you.isHost && (s.party.hostOnlyControl ||
                ['kick', 'setMaxMembers', 'setHostOnlyControl'].includes(action))) {
            this.onError('Only the host may do this.')
            return false
        }
        return this.#send({...fields, type:'control', action})
    }

    #stopTimers(s) {
        for (const timer of [s.second, s.retry, s.handshake, s.scheduled]) clearTimeout(timer)
        clearInterval(s.heartbeat)
    }

    #block(s) {
        const until = Date.now() + 86400000
        this.#blocked.set(s.url + s.code, until)
        if (s.key) stored.set(s.key + '.' + s.code, String(until))
    }

    #reset(s) {
        this.#session = null
        this.#stopTimers(s)
        s.socket?.close()
        s.result?.resolve(null)
        this.onChange(null, null)
    }

    async leave() {
        this.#generation++
        this.#opening = false
        const s = this.#session
        if (!s) return
        this.#block(s)
        this.#reset(s)
        try { await release(s) } catch {
            this.onError('Disconnected locally. The server will expire your slot.')
        }
    }
}
