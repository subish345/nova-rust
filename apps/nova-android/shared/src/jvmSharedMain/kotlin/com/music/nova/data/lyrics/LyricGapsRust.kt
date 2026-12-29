package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust

/** One JNI call per lyric document. Null requests the Kotlin fallback. */
internal object LyricGapsRust {
    fun gaps(lines: List<LyricLine>, minGapMs: Long): LongArray? = NovaRust.runOrNull("lyric_gaps") {
        if (lines.size > Int.MAX_VALUE / 3) return@runOrNull null
        val records = LongArray(lines.size * 3)
        var offset = 0
        for (line in lines) {
            records[offset++] = line.timeMs
            records[offset++] = line.endMs
            records[offset++] = if (line.hasKnownEnd) 1L else 0L
        }
        val out = nativeGaps(records, minGapMs) ?: return@runOrNull null
        if (out.size % 2 != 0) return@runOrNull null
        var previous = -2L
        for (i in out.indices step 2) {
            val afterIndex = out[i]
            val maxIndex = if (afterIndex == -1L) -1L else lines.size - 2L
            if (afterIndex !in -1L..maxIndex || afterIndex <= previous) return@runOrNull null
            previous = afterIndex
        }
        out
    }

    private external fun nativeGaps(records: LongArray, minGapMs: Long): LongArray?
}
