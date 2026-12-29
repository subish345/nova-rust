package com.music.nova.download

import com.music.nova.rust.NovaRust

/**
 * JNI bridge for [Mp4Sidx]. Returns the original [bytes] reference when Rust
 * reports status `[0]` (already indexed, unsupported, or malformed), a spliced
 * array on status `[1]`, or `null` only to request the Kotlin fallback.
 */
internal object Mp4SidxRust {
    fun ensure(bytes: ByteArray): ByteArray? = NovaRust.runOrNull("mp4_sidx") {
        val response = nativeEnsure(bytes) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> if (response.size == 1) bytes else null
            1 -> {
                if (response.size < 5) return@runOrNull null
                val insertAt = readU32Be(response, 1)
                if (insertAt !in 0..bytes.size) return@runOrNull null
                val sidxLen = response.size - 5
                val out = ByteArray(bytes.size + sidxLen)
                bytes.copyInto(out, 0, 0, insertAt)
                response.copyInto(out, insertAt, 5, response.size)
                bytes.copyInto(out, insertAt + sidxLen, insertAt, bytes.size)
                out
            }
            else -> null
        }
    }

    private fun readU32Be(bytes: ByteArray, off: Int): Int {
        val v = ((bytes[off].toLong() and 0xFF) shl 24) or
            ((bytes[off + 1].toLong() and 0xFF) shl 16) or
            ((bytes[off + 2].toLong() and 0xFF) shl 8) or
            (bytes[off + 3].toLong() and 0xFF)
        return if (v > Int.MAX_VALUE) -1 else v.toInt()
    }

    private external fun nativeEnsure(bytes: ByteArray): ByteArray?
}
