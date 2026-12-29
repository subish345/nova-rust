package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Coarse JNI bridge for [withBackgroundVocals].
 *
 * Rust computes trailing-bracket matches, trims, and UTF-16 word split indices;
 * Kotlin verifies `backing.any { it.isLetterOrDigit() }` using runtime JVM/ART
 * Unicode semantics so there is zero drift across JDK 21 and Android API levels.
 */
internal object BackgroundVocalsRust {
    fun withBackgroundVocals(lines: List<LyricLine>): List<LyricLine>? =
        NovaRust.runOrNull("background_vocals") {
            if (lines.size > Int.MAX_VALUE / 2) return@runOrNull null
            val eligible = ByteArray(lines.size)
            val lineMeta = IntArray(lines.size * 2)
            var totalChars = 0L
            var totalWords = 0L
            for ((index, line) in lines.withIndex()) {
                if (line.background != null || line.isGap) continue
                eligible[index] = 1
                lineMeta[index * 2] = line.text.length
                lineMeta[index * 2 + 1] = line.words.size
                totalChars += line.text.length.toLong()
                totalWords += line.words.size.toLong()
            }
            if (totalChars > Int.MAX_VALUE.toLong() || totalWords > Int.MAX_VALUE.toLong()) {
                return@runOrNull null
            }

            val chars = CharArray(totalChars.toInt())
            val wordLens = IntArray(totalWords.toInt())
            var charOff = 0
            var wordOff = 0
            for ((index, line) in lines.withIndex()) {
                if (eligible[index].toInt() == 0) continue
                val tLen = line.text.length
                line.text.toCharArray(chars, charOff, 0, tLen)
                charOff += tLen
                for (word in line.words) {
                    wordLens[wordOff++] = word.text.length
                }
            }

            val raw = nativePlan(eligible, lineMeta, wordLens, chars) ?: return@runOrNull null
            val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
            if (buf.remaining() < 5 || buf.get().toInt() != 1) return@runOrNull null
            val count = buf.int
            if (count < 0 || count.toLong() * 24L != buf.remaining().toLong()) return@runOrNull null
            if (count == 0) return@runOrNull lines

            var out: ArrayList<LyricLine>? = null
            var previousIdx = -1
            for (i in 0 until count) {
                val lineIdx = buf.int
                val open = buf.int
                val leadEnd = buf.int
                val backingStart = buf.int
                val backingEnd = buf.int
                val split = buf.int
                if (lineIdx <= previousIdx || lineIdx >= lines.size || eligible[lineIdx].toInt() == 0) {
                    return@runOrNull null
                }
                previousIdx = lineIdx
                val line = lines[lineIdx]
                val tLen = line.text.length
                if (open <= 0 || open >= tLen || leadEnd <= 0 || leadEnd > open ||
                    backingStart < open || backingEnd <= backingStart || backingEnd > tLen
                ) {
                    return@runOrNull null
                }
                val backing = line.text.substring(backingStart, backingEnd)
                if (!backing.any { it.isLetterOrDigit() }) continue
                val lead = line.text.substring(0, leadEnd)
                val updated = if (split < 0) {
                    if (line.words.isNotEmpty()) return@runOrNull null
                    line.copy(
                        text = lead,
                        background = LyricLine(line.timeMs, backing, sungUntilMs = line.sungUntilMs),
                    )
                } else {
                    if (split == 0 || split >= line.words.size) return@runOrNull null
                    val backingWords = line.words.drop(split)
                    line.copy(
                        text = lead,
                        words = line.words.take(split),
                        background = LyricLine(
                            timeMs = backingWords.first().startMs,
                            text = backing,
                            words = backingWords,
                        ),
                    )
                }
                val list = out ?: ArrayList(lines).also { out = it }
                list[lineIdx] = updated
            }
            out ?: lines
        }

    private external fun nativePlan(
        eligible: ByteArray,
        lineMeta: IntArray,
        wordLens: IntArray,
        text: CharArray,
    ): ByteArray?
}
