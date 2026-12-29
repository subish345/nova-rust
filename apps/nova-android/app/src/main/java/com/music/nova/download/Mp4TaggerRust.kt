package com.music.nova.download

import com.music.nova.data.lyrics.WORD_LYRICS_FIELD
import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream

/**
 * JNI bridge for [Mp4Tagger]. Uses a 1-byte status prefix so `[0]` (unchanged,
 * nothing to write, no `moov`, or malformed box) returns the original [bytes]
 * reference cleanly without triggering the Kotlin fallback.
 */
internal object Mp4TaggerRust {
    fun tag(
        bytes: ByteArray,
        title: String,
        artist: String,
        album: String?,
        lyrics: String?,
        cover: ByteArray?,
        coverIsPng: Boolean,
        wordLyrics: String?,
    ): ByteArray? = NovaRust.runOrNull("mp4_tagger") {
        val fields = encodeFields(title, artist, album, lyrics, wordLyrics)
        val coverBytes = cover?.takeIf { it.isNotEmpty() } ?: EMPTY
        val response = nativeTag(bytes, fields, coverBytes, coverIsPng) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> if (response.size == 1) bytes else null
            1 -> applyPatch(bytes, response)
            else -> null
        }
    }

    private fun applyPatch(bytes: ByteArray, response: ByteArray): ByteArray? {
        // [1][insertAt u32][moovOff u32][moovKind u8][moovNewSize u64][u32Cnt u32]...[u64Cnt u32]...[udta]
        if (response.size < 26) return null
        val insertAt = readU32BeNonNeg(response, 1) ?: return null
        val moovOff = readU32BeNonNeg(response, 5) ?: return null
        val moovKind = response[9].toInt() and 0xFF
        val moovNewSize = readU64Be(response, 10)
        val u32Count = readU32BeNonNeg(response, 18) ?: return null

        var pos = 22
        val u32End = pos.toLong() + u32Count.toLong() * 8L
        if (u32End > response.size.toLong() - 4L) return null
        val u32Start = pos
        pos = u32End.toInt()

        val u64Count = readU32BeNonNeg(response, pos) ?: return null
        pos += 4
        val u64End = pos.toLong() + u64Count.toLong() * 12L
        if (u64End > response.size.toLong()) return null
        val u64Start = pos
        pos = u64End.toInt()

        val udtaLen = response.size - pos
        if (insertAt !in 0..bytes.size || bytes.size.toLong() + udtaLen.toLong() > Int.MAX_VALUE) {
            return null
        }
        when (moovKind) {
            0 -> Unit
            1 -> if (moovOff.toLong() + 4L > insertAt.toLong()) return null
            2 -> if (moovOff.toLong() + 16L > insertAt.toLong()) return null
            else -> return null
        }
        var check = u32Start
        repeat(u32Count) {
            val off = readU32BeNonNeg(response, check) ?: return null
            if (off.toLong() + 4L > insertAt.toLong()) return null
            check += 8
        }
        check = u64Start
        repeat(u64Count) {
            val off = readU32BeNonNeg(response, check) ?: return null
            if (off.toLong() + 8L > insertAt.toLong()) return null
            check += 12
        }

        val out = ByteArray(bytes.size + udtaLen)
        bytes.copyInto(out, 0, 0, insertAt)
        when (moovKind) {
            1 -> writeU32Be(out, moovOff, moovNewSize)
            2 -> writeU64Be(out, moovOff + 8, moovNewSize)
        }
        var p = u32Start
        repeat(u32Count) {
            val off = readU32BeNonNeg(response, p) ?: return null
            writeU32Be(out, off, readU32Be(response, p + 4))
            p += 8
        }
        p = u64Start
        repeat(u64Count) {
            val off = readU32BeNonNeg(response, p) ?: return null
            writeU64Be(out, off, readU64Be(response, p + 4))
            p += 12
        }
        response.copyInto(out, insertAt, pos, response.size)
        bytes.copyInto(out, insertAt + udtaLen, insertAt, bytes.size)
        return out
    }

    /** Pre-filters blank values using Kotlin's Unicode BMP `isNotBlank` before crossing JNI. */
    private fun encodeFields(
        title: String,
        artist: String,
        album: String?,
        lyrics: String?,
        wordLyrics: String?,
    ): ByteArray {
        val out = ByteArrayOutputStream()
        fun add(key: String, value: String?) {
            if (value.isNullOrBlank()) return
            val keyBytes = key.toByteArray(Charsets.US_ASCII)
            val valBytes = value.toByteArray(Charsets.UTF_8)
            out.write(keyBytes.size)
            out.write(keyBytes)
            out.write((valBytes.size ushr 24) and 0xFF)
            out.write((valBytes.size ushr 16) and 0xFF)
            out.write((valBytes.size ushr 8) and 0xFF)
            out.write(valBytes.size and 0xFF)
            out.write(valBytes)
        }
        add("TITLE", title)
        add("ARTIST", artist)
        add("ALBUM", album)
        add("LYRICS", lyrics)
        add(WORD_LYRICS_FIELD, wordLyrics)
        return out.toByteArray()
    }

    private fun readU32Be(bytes: ByteArray, off: Int): Long =
        ((bytes[off].toLong() and 0xFF) shl 24) or
            ((bytes[off + 1].toLong() and 0xFF) shl 16) or
            ((bytes[off + 2].toLong() and 0xFF) shl 8) or
            (bytes[off + 3].toLong() and 0xFF)

    private fun readU32BeNonNeg(bytes: ByteArray, off: Int): Int? {
        val v = readU32Be(bytes, off)
        return if (v > Int.MAX_VALUE) null else v.toInt()
    }

    private fun readU64Be(bytes: ByteArray, off: Int): Long {
        var v = 0L
        for (i in 0 until 8) v = (v shl 8) or (bytes[off + i].toLong() and 0xFF)
        return v
    }

    private fun writeU32Be(bytes: ByteArray, off: Int, value: Long) {
        bytes[off] = ((value shr 24) and 0xFF).toByte()
        bytes[off + 1] = ((value shr 16) and 0xFF).toByte()
        bytes[off + 2] = ((value shr 8) and 0xFF).toByte()
        bytes[off + 3] = (value and 0xFF).toByte()
    }

    private fun writeU64Be(bytes: ByteArray, off: Int, value: Long) {
        for (i in 0 until 8) bytes[off + i] = ((value shr (8 * (7 - i))) and 0xFF).toByte()
    }

    private val EMPTY = ByteArray(0)

    private external fun nativeTag(
        bytes: ByteArray,
        fields: ByteArray,
        cover: ByteArray,
        coverIsPng: Boolean,
    ): ByteArray?
}
