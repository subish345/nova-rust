package com.music.nova.download

import com.music.nova.data.lyrics.WORD_LYRICS_FIELD
import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream

/**
 * JNI bridge for [WebmTagger]. Sends only a small leading prefix plus
 * `fileSize` (retrying once with the full buffer on status `[2]`), keeping
 * full audio payloads off JNI. Returns original [bytes] by reference on `[0]`.
 */
internal object WebmTaggerRust {
    private const val INITIAL_PREFIX = 4096

    fun tag(
        bytes: ByteArray,
        title: String,
        artist: String,
        album: String?,
        lyrics: String?,
        cover: ByteArray?,
        coverMime: String,
        wordLyrics: String?,
    ): ByteArray? = NovaRust.runOrNull("webm_tagger") {
        val fields = encodeFields(title, artist, album, lyrics, wordLyrics)
        val coverBytes = cover?.takeIf { it.isNotEmpty() } ?: EMPTY
        val mimeBytes = coverMime.toByteArray(Charsets.US_ASCII)
        val prefixLen = minOf(bytes.size, INITIAL_PREFIX)
        val head = if (prefixLen == bytes.size) bytes else bytes.copyOf(prefixLen)
        var response = nativeBuild(head, bytes.size.toLong(), fields, coverBytes, mimeBytes)
            ?: return@runOrNull null
        if (response.size == 1 && response[0].toInt() == 2 && prefixLen < bytes.size) {
            response = nativeBuild(bytes, bytes.size.toLong(), fields, coverBytes, mimeBytes)
                ?: return@runOrNull null
        }
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> if (response.size == 1) bytes else null
            1 -> applyPatch(bytes, response)
            else -> null
        }
    }

    private fun applyPatch(bytes: ByteArray, response: ByteArray): ByteArray? {
        if (response.size < 6) return null
        val segSizeOffset = readU32Be(response, 1)
        val vintWidth = response[5].toInt() and 0xFF
        if (vintWidth > 8) return null
        val tailStart = 6 + vintWidth
        if (tailStart > response.size) return null
        val tailLen = response.size - tailStart
        if (vintWidth > 0 && (segSizeOffset < 0 || segSizeOffset + vintWidth > bytes.size)) {
            return null
        }
        val out = bytes.copyOf(bytes.size + tailLen)
        response.copyInto(out, bytes.size, tailStart, response.size)
        if (vintWidth > 0) {
            response.copyInto(out, segSizeOffset, 6, tailStart)
        }
        return out
    }

    /** Pre-filters blank values using Kotlin's Unicode BMP `isBlank` before crossing JNI. */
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

    private fun readU32Be(bytes: ByteArray, off: Int): Int {
        val v = ((bytes[off].toLong() and 0xFF) shl 24) or
            ((bytes[off + 1].toLong() and 0xFF) shl 16) or
            ((bytes[off + 2].toLong() and 0xFF) shl 8) or
            (bytes[off + 3].toLong() and 0xFF)
        return if (v > Int.MAX_VALUE) -1 else v.toInt()
    }

    private val EMPTY = ByteArray(0)

    private external fun nativeBuild(
        head: ByteArray,
        fileSize: Long,
        fields: ByteArray,
        cover: ByteArray,
        coverMime: ByteArray,
    ): ByteArray?
}
