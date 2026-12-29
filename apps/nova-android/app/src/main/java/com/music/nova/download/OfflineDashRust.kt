package com.music.nova.download

import com.music.nova.rust.NovaRust

/**
 * JNI bridge for [OfflineDash.parse] and [OfflineDash.playlist]. Uses a 1-byte
 * status prefix so `[0][errCode]` raises the exact Kotlin refusal message even
 * in `nova.rust.mode=required` instead of falling back.
 */
internal object OfflineDashRust {
    sealed interface ParseResult {
        class Parsed(val plan: OfflineDash.Plan) : ParseResult
        class Refused(val message: String) : ParseResult
    }

    fun parse(manifest: String): ParseResult? = NovaRust.runOrNull("offline_dash") {
        val response = nativeParse(manifest.toByteArray(Charsets.UTF_8)) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> {
                if (response.size != 2) return@runOrNull null
                val msg = errorMessage(response[1].toInt() and 0xFF) ?: return@runOrNull null
                ParseResult.Refused(msg)
            }
            1 -> decodePlan(response)?.let(ParseResult::Parsed)
            else -> null
        }
    }

    fun playlist(seconds: List<Double>): String? = NovaRust.runOrNull("offline_dash") {
        val response = nativePlaylist(seconds.toDoubleArray()) ?: return@runOrNull null
        if (response.isEmpty() || response[0].toInt() != 1) return@runOrNull null
        String(response, 1, response.size - 1, Charsets.UTF_8)
    }

    private fun decodePlan(response: ByteArray): OfflineDash.Plan? {
        if (response.size < 9) return null
        val initLen = readU32BeNonNeg(response, 1) ?: return null
        var pos = 5
        if (pos.toLong() + initLen.toLong() + 4L > response.size.toLong()) return null
        val init = String(response, pos, initLen, Charsets.UTF_8)
        pos += initLen

        val count = readU32BeNonNeg(response, pos) ?: return null
        pos += 4
        val media = ArrayList<String>(count)
        val seconds = ArrayList<Double>(count)
        repeat(count) {
            if (pos.toLong() + 4L > response.size.toLong()) return null
            val urlLen = readU32BeNonNeg(response, pos) ?: return null
            pos += 4
            if (pos.toLong() + urlLen.toLong() + 8L > response.size.toLong()) return null
            media += String(response, pos, urlLen, Charsets.UTF_8)
            pos += urlLen
            seconds += Double.fromBits(readU64Be(response, pos))
            pos += 8
        }
        if (pos != response.size) return null
        return OfflineDash.Plan(init, media, seconds)
    }

    private fun errorMessage(code: Int): String? = when (code) {
        1 -> "Encrypted DASH cannot be saved"
        2 -> "Multi-period DASH cannot be saved"
        3 -> "DASH manifest has no segment template"
        4 -> "DASH manifest has no initialization segment"
        5 -> "DASH manifest has no media template"
        6 -> "Unsupported DASH media template"
        7 -> "DASH manifest has neither a timeline nor a segment duration"
        8 -> "DASH manifest states no duration"
        9 -> "DASH manifest has no segments"
        else -> null
    }

    private fun readU32BeNonNeg(bytes: ByteArray, off: Int): Int? {
        val v = ((bytes[off].toLong() and 0xFF) shl 24) or
            ((bytes[off + 1].toLong() and 0xFF) shl 16) or
            ((bytes[off + 2].toLong() and 0xFF) shl 8) or
            (bytes[off + 3].toLong() and 0xFF)
        return if (v > Int.MAX_VALUE) null else v.toInt()
    }

    private fun readU64Be(bytes: ByteArray, off: Int): Long {
        var v = 0L
        for (i in 0 until 8) v = (v shl 8) or (bytes[off + i].toLong() and 0xFF)
        return v
    }

    private external fun nativeParse(manifest: ByteArray): ByteArray?
    private external fun nativePlaylist(seconds: DoubleArray): ByteArray?
}
