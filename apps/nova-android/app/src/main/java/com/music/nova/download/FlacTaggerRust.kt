package com.music.nova.download

import com.music.nova.data.lyrics.WORD_LYRICS_FIELD
import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream

/**
 * JNI bridge for [FlacTagger]. Uses a 1-byte status prefix so `[0]` (unchanged,
 * truncated, unsupported, or nothing to write) succeeds cleanly in `required`
 * mode instead of triggering the Kotlin fallback.
 */
internal object FlacTaggerRust {
    sealed interface Result {
        data object Unchanged : Result
        class Rewritten(val rewrite: FlacTagger.Rewrite) : Result
    }

    fun header(
        head: ByteArray,
        title: String,
        artist: String,
        album: String?,
        lyrics: String?,
        cover: ByteArray?,
        coverMime: String,
        wordLyrics: String?,
    ): Result? = NovaRust.runOrNull("flac_tagger") {
        val fields = encodeFields(title, artist, album, lyrics, wordLyrics)
        val coverBytes = cover?.takeIf { it.isNotEmpty() } ?: EMPTY
        val mimeBytes = coverMime.toByteArray(Charsets.US_ASCII)
        val response = nativeHeader(head, fields, coverBytes, mimeBytes) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> if (response.size == 1) Result.Unchanged else null
            1 -> {
                if (response.size < 5) return@runOrNull null
                val audioStart = readU32Be(response, 1)
                if (audioStart !in 0..head.size) return@runOrNull null
                Result.Rewritten(FlacTagger.Rewrite(response.copyOfRange(5, response.size), audioStart))
            }
            else -> null
        }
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

    private external fun nativeHeader(
        head: ByteArray,
        fields: ByteArray,
        cover: ByteArray,
        coverMime: ByteArray,
    ): ByteArray?
}
