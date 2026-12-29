package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Coarse JNI bridge for [wordsFromRuns] and [LyricSyllable.normalized]. */
internal object SyllableRunsRust {
    fun normalize(parts: List<LyricSyllable>, length: Int): List<LyricSyllable>? =
        NovaRust.runOrNull("syllable_runs") {
            if (parts.size > Int.MAX_VALUE / 2) return@runOrNull null
            val times = LongArray(parts.size * 2)
            val spans = IntArray(parts.size * 2)
            var offset = 0
            for (part in parts) {
                times[offset] = part.startMs
                times[offset + 1] = part.endMs
                spans[offset] = part.startChar
                spans[offset + 1] = part.endChar
                offset += 2
            }
            val raw = nativeNormalize(times, spans, length) ?: return@runOrNull null
            val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
            if (buf.remaining() < 5 || buf.get().toInt() != 1) return@runOrNull null
            val syllables = readSyllables(buf) ?: return@runOrNull null
            if (buf.hasRemaining()) return@runOrNull null
            syllables
        }

    fun wordsFromRuns(runs: List<TimedRun>, spacingIsExplicit: Boolean): List<LyricWord>? =
        NovaRust.runOrNull("syllable_runs") {
            if (runs.size > Int.MAX_VALUE / 3) return@runOrNull null
            var totalChars = 0L
            for (run in runs) totalChars += run.raw.length.toLong()
            if (totalChars > Int.MAX_VALUE.toLong()) return@runOrNull null

            val meta = LongArray(runs.size * 3)
            val chars = CharArray(totalChars.toInt())
            var metaOff = 0
            var charOff = 0
            for (run in runs) {
                val len = run.raw.length
                meta[metaOff++] = run.startMs
                meta[metaOff++] = run.endMs
                meta[metaOff++] = len.toLong()
                run.raw.toCharArray(chars, charOff, 0, len)
                charOff += len
            }

            val raw = nativeWordsFromRuns(meta, chars, spacingIsExplicit) ?: return@runOrNull null
            val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
            if (buf.remaining() < 5 || buf.get().toInt() != 1) return@runOrNull null
            val wordCount = buf.int
            // Each word encodes startMs (8) + endMs (8) + sliceCount (4) + >=1 slice (8) + syllableCount (4) = 32 bytes.
            if (wordCount < 0 || wordCount.toLong() * 32L > buf.remaining()) return@runOrNull null
            if (wordCount == 0) return@runOrNull if (buf.hasRemaining()) null else emptyList()
            val words = ArrayList<LyricWord>(wordCount)
            for (i in 0 until wordCount) {
                if (buf.remaining() < 20) return@runOrNull null
                val startMs = buf.long
                val endMs = buf.long
                val sliceCount = buf.int
                if (sliceCount <= 0 || sliceCount.toLong() * 8L > buf.remaining()) return@runOrNull null
                val text = if (sliceCount == 1) {
                    val from = buf.int
                    val to = buf.int
                    if (from < 0 || to < from || to > chars.size) return@runOrNull null
                    String(chars, from, to - from)
                } else {
                    val sb = StringBuilder()
                    for (s in 0 until sliceCount) {
                        val from = buf.int
                        val to = buf.int
                        if (from < 0 || to < from || to > chars.size) return@runOrNull null
                        sb.append(chars, from, to - from)
                    }
                    sb.toString()
                }
                val syllables = readSyllables(buf) ?: return@runOrNull null
                words.add(LyricWord(startMs, endMs, text, syllables))
            }
            if (buf.hasRemaining()) return@runOrNull null
            words
        }

    internal fun readSyllables(buf: ByteBuffer): List<LyricSyllable>? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * 24L > buf.remaining()) return null
        if (count == 0) return emptyList()
        val list = ArrayList<LyricSyllable>(count)
        for (i in 0 until count) {
            list.add(
                LyricSyllable(
                    startMs = buf.long,
                    endMs = buf.long,
                    startChar = buf.int,
                    endChar = buf.int,
                ),
            )
        }
        return list
    }

    private external fun nativeNormalize(times: LongArray, spans: IntArray, length: Int): ByteArray?
    private external fun nativeWordsFromRuns(
        meta: LongArray,
        text: CharArray,
        spacingIsExplicit: Boolean,
    ): ByteArray?
}
