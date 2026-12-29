package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Coarse JNI bridge for [EnhancedLrc.parse] and [EnhancedLrc.decodeEntities]. */
internal object EnhancedLrcRust {
    fun decodeEntities(text: String): String? = NovaRust.runOrNull("enhanced_lrc") {
        val raw = nativeDecodeEntities(text.toCharArray()) ?: return@runOrNull null
        if (raw.isEmpty()) return@runOrNull null
        when (raw[0].toInt()) {
            0 -> if (raw.size == 1) text else null
            1 -> {
                val buf = ByteBuffer.wrap(raw, 1, raw.size - 1).order(ByteOrder.BIG_ENDIAN)
                val decoded = readUtf16String(buf) ?: return@runOrNull null
                if (buf.hasRemaining()) return@runOrNull null
                decoded
            }
            else -> null
        }
    }

    fun parse(lrc: String): List<LyricLine>? = NovaRust.runOrNull("enhanced_lrc") {
        val raw = nativeParse(lrc.toCharArray()) ?: return@runOrNull null
        val buf = ByteBuffer.wrap(raw).order(ByteOrder.BIG_ENDIAN)
        if (buf.remaining() < 5 || buf.get().toInt() != 1) return@runOrNull null
        val lineCount = buf.int
        // Each line encodes timeMs (8) + wordCount (4) + textLen (4) = >=16 bytes.
        if (lineCount < 0 || lineCount.toLong() * 16L > buf.remaining()) return@runOrNull null
        if (lineCount == 0) return@runOrNull if (buf.hasRemaining()) null else emptyList()
        val lines = ArrayList<LyricLine>(lineCount)
        for (i in 0 until lineCount) {
            if (buf.remaining() < 12) return@runOrNull null
            val timeMs = buf.long
            val wordCount = buf.int
            // Each word encodes startMs (8) + endMs (8) + wordLen (4) + syllableCount (4) = >=24 bytes.
            if (wordCount < 0 || wordCount.toLong() * 24L > buf.remaining()) return@runOrNull null
            if (wordCount == 0) {
                val text = readUtf16String(buf) ?: return@runOrNull null
                lines.add(LyricLine(timeMs, text))
            } else {
                val words = ArrayList<LyricWord>(wordCount)
                for (w in 0 until wordCount) {
                    if (buf.remaining() < 20) return@runOrNull null
                    val startMs = buf.long
                    val endMs = buf.long
                    val wordText = readUtf16String(buf) ?: return@runOrNull null
                    val syllables = SyllableRunsRust.readSyllables(buf) ?: return@runOrNull null
                    words.add(LyricWord(startMs, endMs, wordText, syllables))
                }
                lines.add(
                    LyricLine(
                        timeMs = timeMs,
                        text = words.joinToString(" ") { it.text },
                        words = words,
                    ),
                )
            }
        }
        if (buf.hasRemaining()) return@runOrNull null
        lines
    }

    private fun readUtf16String(buf: ByteBuffer): String? {
        if (buf.remaining() < 4) return null
        val count = buf.int
        if (count < 0 || count.toLong() * 2L > buf.remaining()) return null
        val chars = CharArray(count)
        for (i in 0 until count) {
            chars[i] = buf.char
        }
        return String(chars)
    }

    private external fun nativeDecodeEntities(text: CharArray): ByteArray?
    private external fun nativeParse(lrc: CharArray): ByteArray?
}
