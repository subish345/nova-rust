package com.music.nova.download

import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream

/**
 * JNI bridge for [ManifestFile]'s pure helpers. Uses `[0]` for definitive
 * refusals/errors and `[1]` for payloads so `required` mode never falls back on
 * valid error paths.
 */
internal object ManifestFileRust {
    sealed interface HlsResult {
        class Parsed(val init: String, val media: List<String>) : HlsResult
        class Refused(val message: String) : HlsResult
    }

    class FlacInit(
        val trackId: Long,
        val timescale: Long,
        val trexDuration: Long,
        val trexSize: Long,
        val blocks: List<Pair<Int, ByteArray>>,
    )

    sealed interface FlacInitResult {
        class Parsed(val init: FlacInit) : FlacInitResult
        class Refused(val message: String) : FlacInitResult
    }

    class SampleRange(val offset: Int, val size: Int)

    sealed interface SamplesResult {
        class Parsed(val ticks: Long, val ranges: List<SampleRange>) : SamplesResult
        data object Unreadable : SamplesResult
    }

    sealed interface HeaderResult {
        class Ready(val bytes: ByteArray) : HeaderResult
        class Refused(val message: String) : HeaderResult
    }

    fun hlsSegments(playlist: String): HlsResult? = NovaRust.runOrNull("manifest_file") {
        val response = nativeHlsSegments(playlist.toCharArray()) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> {
                if (response.size != 2) return@runOrNull null
                val msg = when (response[1].toInt() and 0xFF) {
                    1 -> "Invalid HLS playlist"
                    2 -> "Encrypted HLS cannot be saved"
                    3 -> "HLS playlist has no initialisation segment"
                    4 -> "HLS playlist has no fragments"
                    else -> return@runOrNull null
                }
                HlsResult.Refused(msg)
            }
            1 -> {
                if (response.size < 9) return@runOrNull null
                val initLen = readU32BeNonNeg(response, 1) ?: return@runOrNull null
                var pos = 5
                if (pos.toLong() + initLen.toLong() + 4L > response.size.toLong()) return@runOrNull null
                val init = String(response, pos, initLen, Charsets.UTF_8)
                pos += initLen
                val count = readU32BeNonNeg(response, pos) ?: return@runOrNull null
                pos += 4
                val media = ArrayList<String>(count)
                repeat(count) {
                    if (pos.toLong() + 4L > response.size.toLong()) return@runOrNull null
                    val len = readU32BeNonNeg(response, pos) ?: return@runOrNull null
                    pos += 4
                    if (pos.toLong() + len.toLong() > response.size.toLong()) return@runOrNull null
                    media += String(response, pos, len, Charsets.UTF_8)
                    pos += len
                }
                if (pos != response.size) return@runOrNull null
                HlsResult.Parsed(init, media)
            }
            else -> null
        }
    }

    fun flacInit(init: ByteArray): FlacInitResult? = NovaRust.runOrNull("manifest_file") {
        val response = nativeFlacInit(init) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> {
                if (response.size < 2) return@runOrNull null
                val code = response[1].toInt() and 0xFF
                val msg = when (code) {
                    1 -> if (response.size == 2) "Not an MP4 initialisation segment" else return@runOrNull null
                    2 -> if (response.size == 2) "No track header" else return@runOrNull null
                    3 -> if (response.size == 2) "No media header" else return@runOrNull null
                    4 -> if (response.size == 2) "No sample description" else return@runOrNull null
                    5 -> {
                        if (response.size < 3) return@runOrNull null
                        val entryType = when (response[2].toInt() and 0xFF) {
                            0 -> if (response.size == 3) "unknown" else return@runOrNull null
                            1 -> if (response.size == 7) String(response, 3, 4, Charsets.ISO_8859_1) else return@runOrNull null
                            else -> return@runOrNull null
                        }
                        "Stream is $entryType, not FLAC"
                    }
                    6 -> if (response.size == 2) "FLAC stream has no dfLa" else return@runOrNull null
                    7 -> if (response.size == 2) "FLAC stream has no STREAMINFO" else return@runOrNull null
                    else -> return@runOrNull null
                }
                FlacInitResult.Refused(msg)
            }
            1 -> {
                if (response.size < 21) return@runOrNull null
                val trackId = readU32Be(response, 1)
                val timescale = readU32Be(response, 5)
                val trexDur = readU32Be(response, 9)
                val trexSize = readU32Be(response, 13)
                val count = readU32BeNonNeg(response, 17) ?: return@runOrNull null
                var pos = 21
                val blocks = ArrayList<Pair<Int, ByteArray>>(count)
                repeat(count) {
                    if (pos.toLong() + 5L > response.size.toLong()) return@runOrNull null
                    val type = response[pos].toInt() and 0xFF
                    val len = readU32BeNonNeg(response, pos + 1) ?: return@runOrNull null
                    pos += 5
                    if (pos.toLong() + len.toLong() > response.size.toLong()) return@runOrNull null
                    blocks += type to response.copyOfRange(pos, pos + len)
                    pos += len
                }
                if (pos != response.size) return@runOrNull null
                FlacInitResult.Parsed(FlacInit(trackId, timescale, trexDur, trexSize, blocks))
            }
            else -> null
        }
    }

    fun flacSegmentSamples(
        segment: ByteArray,
        trackId: Long,
        trexDuration: Long,
        trexSize: Long,
    ): SamplesResult? = NovaRust.runOrNull("manifest_file") {
        val response = nativeFlacSegmentSamples(
            segment,
            trackId.toInt(),
            trexDuration.toInt(),
            trexSize.toInt(),
        ) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> if (response.size == 1) SamplesResult.Unreadable else null
            1 -> {
                if (response.size < 13) return@runOrNull null
                val ticks = readU64Be(response, 1)
                val count = readU32BeNonNeg(response, 9) ?: return@runOrNull null
                if (13L + count.toLong() * 8L != response.size.toLong()) return@runOrNull null
                val ranges = ArrayList<SampleRange>(count)
                var pos = 13
                repeat(count) {
                    val off = readU32BeNonNeg(response, pos) ?: return@runOrNull null
                    val sz = readU32BeNonNeg(response, pos + 4) ?: return@runOrNull null
                    if (off.toLong() + sz.toLong() > segment.size.toLong()) return@runOrNull null
                    ranges += SampleRange(off, sz)
                    pos += 8
                }
                SamplesResult.Parsed(ticks, ranges)
            }
            else -> null
        }
    }

    fun flacFinalizeHeader(
        blocks: List<Pair<Int, ByteArray>>,
        timescale: Long,
        ticks: Long,
    ): HeaderResult? = NovaRust.runOrNull("manifest_file") {
        val encoded = encodeBlocks(blocks)
        val response = nativeFlacFinalizeHeader(encoded, timescale.toInt(), ticks) ?: return@runOrNull null
        if (response.isEmpty()) return@runOrNull null
        when (response[0].toInt()) {
            0 -> {
                if (response.size != 2) return@runOrNull null
                val msg = when (response[1].toInt() and 0xFF) {
                    1 -> "Manifest held no audio"
                    2 -> "FLAC stream has no STREAMINFO"
                    else -> return@runOrNull null
                }
                HeaderResult.Refused(msg)
            }
            1 -> HeaderResult.Ready(response.copyOfRange(1, response.size))
            else -> null
        }
    }

    fun m4aSegmentRanges(segment: ByteArray): List<SampleRange>? = NovaRust.runOrNull("manifest_file") {
        val response = nativeM4aSegmentRanges(segment) ?: return@runOrNull null
        if (response.size < 5 || response[0].toInt() != 1) return@runOrNull null
        val count = readU32BeNonNeg(response, 1) ?: return@runOrNull null
        if (5L + count.toLong() * 8L != response.size.toLong()) return@runOrNull null
        val out = ArrayList<SampleRange>(count)
        var pos = 5
        repeat(count) {
            val off = readU32BeNonNeg(response, pos) ?: return@runOrNull null
            val sz = readU32BeNonNeg(response, pos + 4) ?: return@runOrNull null
            if (off.toLong() + sz.toLong() > segment.size.toLong()) return@runOrNull null
            out += SampleRange(off, sz)
            pos += 8
        }
        out
    }

    private fun encodeBlocks(blocks: List<Pair<Int, ByteArray>>): ByteArray {
        val out = ByteArrayOutputStream()
        fun writeU32(v: Int) {
            out.write((v ushr 24) and 0xFF)
            out.write((v ushr 16) and 0xFF)
            out.write((v ushr 8) and 0xFF)
            out.write(v and 0xFF)
        }
        writeU32(blocks.size)
        for ((type, body) in blocks) {
            out.write(type and 0xFF)
            writeU32(body.size)
            out.write(body)
        }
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

    private external fun nativeHlsSegments(playlist: CharArray): ByteArray?
    private external fun nativeFlacInit(init: ByteArray): ByteArray?
    private external fun nativeFlacSegmentSamples(
        segment: ByteArray,
        trackId: Int,
        trexDuration: Int,
        trexSize: Int,
    ): ByteArray?
    private external fun nativeFlacFinalizeHeader(
        blocks: ByteArray,
        timescale: Int,
        ticks: Long,
    ): ByteArray?
    private external fun nativeM4aSegmentRanges(segment: ByteArray): ByteArray?
}
