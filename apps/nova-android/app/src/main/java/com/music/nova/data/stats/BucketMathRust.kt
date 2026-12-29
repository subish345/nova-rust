package com.music.nova.data.stats

import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Coarse JNI bridge for [BucketMath] pure counter arithmetic (`plus`, `minus`, `isEmpty`). */
internal object BucketMathRust {
    private const val FEATURE = "bucket_math"

    private const val FLAG_TRACK_ALBUM = 1 shl 0
    private const val FLAG_TRACK_ALBUM_ID = 1 shl 1
    private const val FLAG_TRACK_ARTIST_ID = 1 shl 2
    private const val FLAG_TRACK_ART = 1 shl 3

    private const val FLAG_NAME_ART = 1 shl 0
    private const val FLAG_NAME_ID = 1 shl 1

    private const val DAY_MS_BYTES = 12L
    private const val DAY_STATS_BYTES = 16L
    private const val MOOD_BYTES = 8L
    private const val PLUS_TRACK_MIN_BYTES = 60L
    private const val PLUS_NAME_MIN_BYTES = 36L
    private const val MINUS_ITEM_MIN_BYTES = 20L

    private class Interner {
        private val map = HashMap<String, Int>()
        val values = ArrayList<String>()

        fun id(key: String): Int = map.getOrPut(key) {
            val next = values.size
            values.add(key)
            next
        }
    }

    fun plus(
        a: StoredBucket,
        b: StoredBucket,
        artistKeyOf: (NameEntry) -> String,
        albumKeyOf: (NameEntry) -> String,
    ): StoredBucket? = NovaRust.runOrNull(FEATURE) {
        val trackKeys = Interner()
        val artistKeys = Interner()
        val albumKeys = Interner()
        val dayKeys = Interner()
        val moodKeys = Interner()

        val aBytes = encodeBucket(a, artistKeyOf, albumKeyOf, trackKeys, artistKeys, albumKeys, dayKeys, moodKeys, true)
        val bBytes = encodeBucket(b, artistKeyOf, albumKeyOf, trackKeys, artistKeys, albumKeys, dayKeys, moodKeys, true)
        val raw = nativePlus(aBytes, bBytes) ?: return@runOrNull null

        val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
        if (buf.remaining() < 1 + 4 + 24 * 8 || buf.get().toInt() != 1) return@runOrNull null
        val version = buf.int
        val hours = readHours(buf)
        val days = readDayMsMap(buf) ?: return@runOrNull null

        val allTracks = ArrayList<TrackEntry>(a.tracks.size + b.tracks.size).apply {
            addAll(a.tracks)
            addAll(b.tracks)
        }
        val tracks = readPlusTracks(buf, allTracks, dayKeys.values) ?: return@runOrNull null

        val allArtists = ArrayList<NameEntry>(a.artists.size + b.artists.size).apply {
            addAll(a.artists)
            addAll(b.artists)
        }
        val artists = readPlusNames(buf, allArtists, dayKeys.values) ?: return@runOrNull null

        val allAlbums = ArrayList<NameEntry>(a.albums.size + b.albums.size).apply {
            addAll(a.albums)
            addAll(b.albums)
        }
        val albums = readPlusNames(buf, allAlbums, dayKeys.values) ?: return@runOrNull null

        val trackDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        val artistDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        val albumDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        val moodCounts = readMoodMap(buf, moodKeys.values) ?: return@runOrNull null
        if (buf.hasRemaining()) return@runOrNull null

        StoredBucket(
            version = version,
            month = a.month,
            tracks = tracks,
            artists = artists,
            albums = albums,
            hours = hours,
            days = days,
            trackDays = trackDays.value,
            artistDays = artistDays.value,
            albumDays = albumDays.value,
            moodCounts = moodCounts,
        )
    }

    fun minus(
        a: StoredBucket,
        b: StoredBucket,
        artistKeyOf: (NameEntry) -> String,
        albumKeyOf: (NameEntry) -> String,
    ): StoredBucket? = NovaRust.runOrNull(FEATURE) {
        val trackKeys = Interner()
        val artistKeys = Interner()
        val albumKeys = Interner()
        val dayKeys = Interner()
        val moodKeys = Interner()

        val aBytes = encodeBucket(a, artistKeyOf, albumKeyOf, trackKeys, artistKeys, albumKeys, dayKeys, moodKeys, false)
        val bBytes = encodeBucket(b, artistKeyOf, albumKeyOf, trackKeys, artistKeys, albumKeys, dayKeys, moodKeys, false)
        val raw = nativeMinus(aBytes, bBytes) ?: return@runOrNull null

        val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
        if (buf.remaining() < 1 + 4 + 24 * 8 || buf.get().toInt() != 1) return@runOrNull null
        val version = buf.int
        val hours = readHours(buf)
        val days = readDayMsMap(buf) ?: return@runOrNull null
        val tracks = readMinusTracks(buf, a.tracks, dayKeys.values) ?: return@runOrNull null
        val artists = readMinusNames(buf, a.artists, dayKeys.values) ?: return@runOrNull null
        val albums = readMinusNames(buf, a.albums, dayKeys.values) ?: return@runOrNull null
        val trackDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        val artistDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        val albumDays = readOptDayStats(buf, dayKeys.values) ?: return@runOrNull null
        if (buf.hasRemaining()) return@runOrNull null

        StoredBucket(
            version = version,
            month = a.month,
            tracks = tracks,
            artists = artists,
            albums = albums,
            hours = hours,
            days = days,
            trackDays = trackDays.value,
            artistDays = artistDays.value,
            albumDays = albumDays.value,
        )
    }

    fun isEmpty(bucket: StoredBucket): Boolean? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeIsEmpty(
            trackCount = bucket.tracks.size,
            hours = bucket.hours.toLongArray(),
            dayValues = bucket.days.values.toLongArray(),
        ) ?: return@runOrNull null
        if (raw.size != 2 || raw[0] != 1) return@runOrNull null
        when (raw[1]) {
            0 -> false
            1 -> true
            else -> null
        }
    }

    private fun encodeBucket(
        bucket: StoredBucket,
        artistKeyOf: (NameEntry) -> String,
        albumKeyOf: (NameEntry) -> String,
        trackKeys: Interner,
        artistKeys: Interner,
        albumKeys: Interner,
        dayKeys: Interner,
        moodKeys: Interner,
        includeMoods: Boolean,
    ): ByteArray {
        val bytes = ByteArrayOutputStream(256)
        val out = DataOutputStream(bytes)
        out.writeInt(bucket.version)
        out.writeInt(bucket.hours.size)
        for (h in bucket.hours) out.writeLong(h)
        out.writeInt(bucket.days.size)
        for ((day, ms) in bucket.days) {
            out.writeInt(day)
            out.writeLong(ms)
        }
        out.writeInt(bucket.tracks.size)
        for (track in bucket.tracks) {
            out.writeInt(trackKeys.id(track.id))
            var flags = 0
            if (track.album != null) flags = flags or FLAG_TRACK_ALBUM
            if (track.albumId != null) flags = flags or FLAG_TRACK_ALBUM_ID
            if (track.artistId != null) flags = flags or FLAG_TRACK_ARTIST_ID
            if (track.art != null) flags = flags or FLAG_TRACK_ART
            out.writeInt(flags)
            out.writeLong(track.ms)
            out.writeInt(track.plays)
            out.writeLong(track.last)
            out.writeInt(track.skips)
            out.writeInt(track.earlySkips)
            out.writeLong(track.lastSkippedAt)
            writeDayStats(out, track.days, dayKeys)
        }
        writeNameList(out, bucket.artists, artistKeyOf, artistKeys, dayKeys)
        writeNameList(out, bucket.albums, albumKeyOf, albumKeys, dayKeys)
        writeOptDayStats(out, bucket.trackDays, dayKeys)
        writeOptDayStats(out, bucket.artistDays, dayKeys)
        writeOptDayStats(out, bucket.albumDays, dayKeys)
        if (includeMoods) {
            out.writeInt(bucket.moodCounts.size)
            for ((mood, count) in bucket.moodCounts) {
                out.writeInt(moodKeys.id(mood))
                out.writeInt(count)
            }
        } else {
            out.writeInt(0)
        }
        out.flush()
        return bytes.toByteArray()
    }

    private fun writeNameList(
        out: DataOutputStream,
        list: List<NameEntry>,
        keyOf: (NameEntry) -> String,
        keys: Interner,
        dayKeys: Interner,
    ) {
        out.writeInt(list.size)
        for (entry in list) {
            out.writeInt(keys.id(keyOf(entry)))
            var flags = 0
            if (entry.art != null) flags = flags or FLAG_NAME_ART
            if (entry.id != null) flags = flags or FLAG_NAME_ID
            out.writeInt(flags)
            out.writeLong(entry.ms)
            out.writeInt(entry.plays)
            out.writeInt(entry.skips)
            out.writeInt(entry.earlySkips)
            writeDayStats(out, entry.days, dayKeys)
        }
    }

    private fun writeDayStats(out: DataOutputStream, days: Map<String, DayStats>, dayKeys: Interner) {
        out.writeInt(days.size)
        for ((day, stats) in days) {
            out.writeInt(dayKeys.id(day))
            out.writeLong(stats.ms)
            out.writeInt(stats.plays)
        }
    }

    private fun writeOptDayStats(out: DataOutputStream, days: Map<String, DayStats>?, dayKeys: Interner) {
        if (days == null) {
            out.writeByte(0)
        } else {
            out.writeByte(1)
            writeDayStats(out, days, dayKeys)
        }
    }

    private class OptMap(val value: Map<String, DayStats>?)

    private fun readHours(buf: ByteBuffer): List<Long> = List(24) { buf.long }

    private fun readDayMsMap(buf: ByteBuffer): Map<Int, Long>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * DAY_MS_BYTES > buf.remaining()) return null
        val out = LinkedHashMap<Int, Long>(count)
        for (i in 0 until count) {
            out[buf.int] = buf.long
        }
        return out
    }

    private fun readDayStats(buf: ByteBuffer, dayKeyNames: List<String>): MutableMap<String, DayStats>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * DAY_STATS_BYTES > buf.remaining()) return null
        val out = LinkedHashMap<String, DayStats>(count)
        for (i in 0 until count) {
            val keyId = buf.int
            val ms = buf.long
            val plays = buf.int
            if (keyId !in dayKeyNames.indices) return null
            out[dayKeyNames[keyId]] = DayStats(ms = ms, plays = plays)
        }
        return out
    }

    private fun readOptDayStats(buf: ByteBuffer, dayKeyNames: List<String>): OptMap? {
        if (buf.remaining() < 1) return null
        return when (buf.get().toInt()) {
            0 -> OptMap(null)
            1 -> OptMap(readDayStats(buf, dayKeyNames) ?: return null)
            else -> null
        }
    }

    private fun readPlusTracks(
        buf: ByteBuffer,
        allTracks: List<TrackEntry>,
        dayKeyNames: List<String>,
    ): List<TrackEntry>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * PLUS_TRACK_MIN_BYTES > buf.remaining()) return null
        val out = ArrayList<TrackEntry>(count)
        for (i in 0 until count) {
            if (buf.remaining() < PLUS_TRACK_MIN_BYTES) return null
            val primaryIdx = buf.int
            val albumSrc = buf.int
            val albumIdSrc = buf.int
            val artistIdSrc = buf.int
            val artSrc = buf.int
            val ms = buf.long
            val plays = buf.int
            val last = buf.long
            val skips = buf.int
            val earlySkips = buf.int
            val lastSkippedAt = buf.long
            val days = readDayStats(buf, dayKeyNames) ?: return null
            if (primaryIdx !in allTracks.indices) return null
            if (albumSrc != -1 && albumSrc !in allTracks.indices) return null
            if (albumIdSrc != -1 && albumIdSrc !in allTracks.indices) return null
            if (artistIdSrc != -1 && artistIdSrc !in allTracks.indices) return null
            if (artSrc != -1 && artSrc !in allTracks.indices) return null
            val primary = allTracks[primaryIdx]
            out.add(
                primary.copy(
                    album = if (albumSrc >= 0) allTracks[albumSrc].album else null,
                    albumId = if (albumIdSrc >= 0) allTracks[albumIdSrc].albumId else null,
                    artistId = if (artistIdSrc >= 0) allTracks[artistIdSrc].artistId else null,
                    art = if (artSrc >= 0) allTracks[artSrc].art else null,
                    ms = ms,
                    plays = plays,
                    last = last,
                    skips = skips,
                    earlySkips = earlySkips,
                    lastSkippedAt = lastSkippedAt,
                    days = days,
                ),
            )
        }
        return out
    }

    private fun readPlusNames(
        buf: ByteBuffer,
        allNames: List<NameEntry>,
        dayKeyNames: List<String>,
    ): List<NameEntry>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * PLUS_NAME_MIN_BYTES > buf.remaining()) return null
        val out = ArrayList<NameEntry>(count)
        for (i in 0 until count) {
            if (buf.remaining() < PLUS_NAME_MIN_BYTES) return null
            val primaryIdx = buf.int
            val artSrc = buf.int
            val idSrc = buf.int
            val ms = buf.long
            val plays = buf.int
            val skips = buf.int
            val earlySkips = buf.int
            val days = readDayStats(buf, dayKeyNames) ?: return null
            if (primaryIdx !in allNames.indices) return null
            if (artSrc != -1 && artSrc !in allNames.indices) return null
            if (idSrc != -1 && idSrc !in allNames.indices) return null
            val primary = allNames[primaryIdx]
            out.add(
                primary.copy(
                    art = if (artSrc >= 0) allNames[artSrc].art else null,
                    id = if (idSrc >= 0) allNames[idSrc].id else null,
                    ms = ms,
                    plays = plays,
                    skips = skips,
                    earlySkips = earlySkips,
                    days = days,
                ),
            )
        }
        return out
    }

    private fun readMinusTracks(
        buf: ByteBuffer,
        source: List<TrackEntry>,
        dayKeyNames: List<String>,
    ): List<TrackEntry>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * MINUS_ITEM_MIN_BYTES > buf.remaining()) return null
        val out = ArrayList<TrackEntry>(count)
        for (i in 0 until count) {
            if (buf.remaining() < MINUS_ITEM_MIN_BYTES) return null
            val srcIdx = buf.int
            val ms = buf.long
            val plays = buf.int
            val days = readDayStats(buf, dayKeyNames) ?: return null
            if (srcIdx !in source.indices) return null
            out.add(source[srcIdx].copy(ms = ms, plays = plays, days = days))
        }
        return out
    }

    private fun readMinusNames(
        buf: ByteBuffer,
        source: List<NameEntry>,
        dayKeyNames: List<String>,
    ): List<NameEntry>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * MINUS_ITEM_MIN_BYTES > buf.remaining()) return null
        val out = ArrayList<NameEntry>(count)
        for (i in 0 until count) {
            if (buf.remaining() < MINUS_ITEM_MIN_BYTES) return null
            val srcIdx = buf.int
            val ms = buf.long
            val plays = buf.int
            val days = readDayStats(buf, dayKeyNames) ?: return null
            if (srcIdx !in source.indices) return null
            out.add(source[srcIdx].copy(ms = ms, plays = plays, days = days))
        }
        return out
    }

    private fun readMoodMap(buf: ByteBuffer, moodKeyNames: List<String>): Map<String, Int>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * MOOD_BYTES > buf.remaining()) return null
        val out = LinkedHashMap<String, Int>(count)
        for (i in 0 until count) {
            val keyId = buf.int
            val value = buf.int
            if (keyId !in moodKeyNames.indices) return null
            out[moodKeyNames[keyId]] = value
        }
        return out
    }

    private external fun nativePlus(aBytes: ByteArray, bBytes: ByteArray): ByteArray?
    private external fun nativeMinus(aBytes: ByteArray, bBytes: ByteArray): ByteArray?
    private external fun nativeIsEmpty(trackCount: Int, hours: LongArray, dayValues: LongArray): IntArray?
}
