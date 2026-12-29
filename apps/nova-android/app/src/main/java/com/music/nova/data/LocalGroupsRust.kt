package com.music.nova.data

import com.music.nova.data.model.Song
import com.music.nova.rust.NovaRust
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Coarse JNI bridge for [LocalGroups] pure id parsing, path helpers, and pre-keyed index sorts. */
internal object LocalGroupsRust {
    private const val FEATURE = "local_groups"

    private const val KIND_ALBUM = 0
    private const val KIND_ARTIST = 1
    private const val KIND_FOLDER = 2

    fun parse(browseId: String): Result<LocalGroups.Parsed?>? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeParse(browseId.toCharArray()) ?: return@runOrNull null
        if (raw.isEmpty()) return@runOrNull null
        when (raw[0]) {
            0 -> if (raw.size == 1) Result.success(null) else null
            1 -> {
                if (raw.size != 5) return@runOrNull null
                val kind = when (raw[1]) {
                    KIND_ALBUM -> "album"
                    KIND_ARTIST -> "artist"
                    KIND_FOLDER -> "folder"
                    else -> return@runOrNull null
                }
                val folderStart = raw[2]
                val folderEnd = raw[3]
                val nameStart = raw[4]
                if (folderStart < 0 || folderStart >= folderEnd || nameStart != folderEnd + 1 || nameStart > browseId.length) {
                    return@runOrNull null
                }
                Result.success(
                    LocalGroups.Parsed(
                        kind = kind,
                        folderId = "local:" + browseId.substring(folderStart, folderEnd),
                        name = browseId.substring(nameStart),
                    ),
                )
            }
            else -> null
        }
    }

    fun directory(localPath: String): Result<String?>? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeDirectory(localPath.toCharArray()) ?: return@runOrNull null
        if (raw.isEmpty()) return@runOrNull null
        when (raw[0].toInt()) {
            0 -> if (raw.size == 1) Result.success(null) else null
            1 -> {
                if (raw.size < 5) return@runOrNull null
                val buf = ByteBuffer.wrap(raw, 1, raw.size - 1).order(ByteOrder.BIG_ENDIAN)
                val count = buf.int
                if (count < 0 || count.toLong() * 2L != buf.remaining().toLong()) return@runOrNull null
                val chars = CharArray(count)
                for (i in 0 until count) {
                    chars[i] = buf.char
                }
                Result.success(String(chars))
            }
            else -> null
        }
    }

    fun folderPathParts(path: String): Pair<Int, Int>? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeFolderPathParts(path.toCharArray()) ?: return@runOrNull null
        if (raw.size != 3 || raw[0] != 1) return@runOrNull null
        val lastSlash = raw[1]
        val readableStart = raw[2]
        if (lastSlash == -1) {
            if (readableStart != 0) return@runOrNull null
            return@runOrNull lastSlash to readableStart
        }
        if (lastSlash !in path.indices || readableStart !in 0..lastSlash) return@runOrNull null
        lastSlash to readableStart
    }

    fun sortForAlbum(songs: List<Song>): List<Song>? = NovaRust.runOrNull(FEATURE) {
        val n = songs.size
        val hasTrack = ByteArray(n) { if (songs[it].trackNumber != null) 1 else 0 }
        val trackNumbers = IntArray(n) { songs[it].trackNumber ?: Int.MAX_VALUE }
        val titleRanks = equivalenceRanks(songs.map { it.title }, String.CASE_INSENSITIVE_ORDER)
        val raw = nativeSortAlbumIndices(hasTrack, trackNumbers, titleRanks) ?: return@runOrNull null
        if (raw.isEmpty()) return@runOrNull null
        when (raw[0]) {
            0 -> if (raw.size == 1 && hasTrack.all { it.toInt() == 0 }) songs else null
            1 -> {
                if (raw.size != 1 + n) return@runOrNull null
                val out = ArrayList<Song>(n)
                for (i in 1 until raw.size) {
                    val idx = raw[i]
                    if (idx !in songs.indices) return@runOrNull null
                    out.add(songs[idx])
                }
                out
            }
            else -> null
        }
    }

    fun <T> sortByTwoLongs(
        items: List<T>,
        primary: LongArray,
        descPrimary: Boolean,
        secondary: LongArray,
    ): List<T>? = NovaRust.runOrNull(FEATURE) {
        val n = items.size
        if (primary.size != n || secondary.size != n) return@runOrNull null
        val raw = nativeSortByTwoLongs(primary, descPrimary, secondary) ?: return@runOrNull null
        if (raw.size != 1 + n || raw[0] != 1) return@runOrNull null
        val out = ArrayList<T>(n)
        for (i in 1 until raw.size) {
            val idx = raw[i]
            if (idx !in items.indices) return@runOrNull null
            out.add(items[idx])
        }
        out
    }

    /** Assigns identical integer ranks to comparator-equal keys so Rust's stable sort matches Kotlin. */
    fun equivalenceRanks(keys: List<String>, comparator: Comparator<String>): IntArray {
        if (keys.isEmpty()) return IntArray(0)
        val sorted = keys.distinct().sortedWith(comparator)
        val rankMap = HashMap<String, Int>(sorted.size * 2)
        var rank = 0
        for (i in sorted.indices) {
            if (i > 0 && comparator.compare(sorted[i - 1], sorted[i]) != 0) rank++
            rankMap[sorted[i]] = rank
        }
        return IntArray(keys.size) { rankMap.getValue(keys[it]) }
    }

    fun equivalenceLongRanks(keys: List<String>, comparator: Comparator<String>): LongArray {
        val ranks = equivalenceRanks(keys, comparator)
        return LongArray(ranks.size) { ranks[it].toLong() }
    }

    private external fun nativeParse(browseId: CharArray): IntArray?
    private external fun nativeDirectory(localPath: CharArray): ByteArray?
    private external fun nativeFolderPathParts(path: CharArray): IntArray?
    private external fun nativeSortAlbumIndices(
        hasTrack: ByteArray,
        trackNumbers: IntArray,
        titleRanks: IntArray,
    ): IntArray?
    private external fun nativeSortByTwoLongs(
        primary: LongArray,
        descPrimary: Boolean,
        secondary: LongArray,
    ): IntArray?
}
