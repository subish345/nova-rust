package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream

class ManifestFileRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native manifest_file call ran", NovaRust.wasUsed("manifest_file"))
        }
    }

    private fun u32(v: Long) = ByteArray(4) { (v shr (8 * (3 - it))).toByte() }
    private fun u64(v: Long) = ByteArray(8) { (v shr (8 * (7 - it))).toByte() }

    private fun box(type: String, vararg parts: ByteArray): ByteArray {
        val body = ByteArrayOutputStream().also { o -> parts.forEach(o::write) }.toByteArray()
        return u32(8L + body.size) + type.toByteArray(Charsets.ISO_8859_1) + body
    }

    private val streamInfo = ByteArray(34).also {
        // 44100 Hz, stereo, 16-bit
        it[10] = 0x0A
        it[11] = 0xC4.toByte()
        it[12] = 0x42
        it[13] = 0xF0.toByte()
    }

    private fun init(
        entry: String = "fLaC",
        version1: Boolean = false,
        withDfla: Boolean = true,
        info: ByteArray = streamInfo,
        timescale: Long = 44_100,
    ): ByteArray {
        val entryChildren = if (withDfla) {
            arrayOf(box("dfLa", u32(0), byteArrayOf(0x80.toByte(), 0, 0, info.size.toByte()), info))
        } else {
            emptyArray()
        }
        val stsd = if (entry.isEmpty()) {
            box("stsd", u32(0), u32(0))
        } else {
            box("stsd", u32(0), u32(1), box(entry, ByteArray(28), *entryChildren))
        }
        val mdhd = if (version1) {
            box("mdhd", u32(0x0100_0000), u64(0), u64(0), u32(timescale), u64(0), u32(0))
        } else {
            box("mdhd", u32(0), u32(0), u32(0), u32(timescale), u32(0), u32(0))
        }
        val tkhd = if (version1) {
            box("tkhd", u32(0x0100_0000), u64(0), u64(0), u32(1), u32(0), u64(0))
        } else {
            box("tkhd", u32(0), u32(0), u32(0), u32(1), u32(0), u32(0))
        }
        val trak = box("trak", tkhd, box("mdia", mdhd, box("minf", box("stbl", stsd))))
        val trex = box("trex", u32(0), u32(1), u32(1), u32(0), u32(0), u32(0))
        return box("ftyp", "iso8".toByteArray()) + box("moov", trak, box("mvex", trex))
    }

    private fun segment(payloadSize: Int, ticks: Long, baseDataOffsetFlag: Boolean = false): ByteArray {
        val tfhdFlags = if (baseDataOffsetFlag) 0x20001L else 0x20000L
        val tfhd = box("tfhd", u32(tfhdFlags), u32(1))
        val trun = box("trun", u32(0x300), u32(1), u32(ticks), u32(payloadSize.toLong()))
        val moof = box("moof", box("traf", tfhd, trun))
        val mdat = box("mdat", ByteArray(payloadSize) { (it * 5 + 1).toByte() })
        return box("styp", "msdh".toByteArray()) + box("sidx", ByteArray(16)) + moof + mdat
    }

    @Test
    fun hlsSegmentsMatchesKotlinIncludingMultiChunkUtf16AndErrors() {
        val longTail = List(600) { "segment-${it.toString().padStart(4, '0')}.m4s" }.joinToString("\r\n")
        val valid = "#EXTM3U\r\n#EXT-X-KEY:METHOD=NONE\r\n#EXT-X-MAP:URI=\"a.mp4\",URI=\"init.mp4\"\r\n  \u00a0  \rseg0.m4s\n$longTail\n"
        assertTrue(valid.length > 4096) // exercises multi-chunk read_jchars (> 8 KiB) with partial final chunk
        assertEquals(ManifestFile.hlsSegmentsKotlin(valid), ManifestFile.hlsSegments(valid))

        val errors = listOf(
            "not a playlist",
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\nseg.m4s",
            "#EXTM3U\nseg.m4s",
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n  \u00a0\u2003  \n#comment",
        )
        for (e in errors) {
            assertEquals(
                runCatching { ManifestFile.hlsSegmentsKotlin(e) }.exceptionOrNull()?.message,
                runCatching { ManifestFile.hlsSegments(e) }.exceptionOrNull()?.message,
            )
        }
        checkNativeMode()
    }

    @Test
    fun flacInitSegmentsFinalizeAndM4aRangesMatchKotlin() {
        val probe = ManifestFileRust.flacInit(init())
        if (probe == null) {
            if (System.getProperty("nova.rust.mode") == "required") {
                assertTrue("No native manifest_file call ran", false)
            }
            return
        }
        // v0 & v1 init parity
        for (v1 in listOf(false, true)) {
            val initBytes = init(version1 = v1, timescale = 48_000)
            val expectedInit = ManifestFile.flacInitKotlin(initBytes)
            val actualInit = (ManifestFileRust.flacInit(initBytes) as ManifestFileRust.FlacInitResult.Parsed).init
            assertEquals(expectedInit.trackId, actualInit.trackId)
            assertEquals(expectedInit.timescale, actualInit.timescale)
            assertEquals(expectedInit.trexDuration, actualInit.trexDuration)
            assertEquals(expectedInit.trexSize, actualInit.trexSize)
            assertEquals(expectedInit.blocks.size, actualInit.blocks.size)
            expectedInit.blocks.zip(actualInit.blocks).forEach { (e, a) ->
                assertEquals(e.first, a.first)
                assertArrayEquals(e.second, a.second)
            }

            // Finalize header parity (scaled rate 44100 vs timescale 48000, multi-block last flag).
            val multiBlocks = listOf(0 to streamInfo, 4 to byteArrayOf(1, 2, 3, 4))
            val expectedHdr = ManifestFile.flacFinalizeHeaderKotlin(multiBlocks, 48_000, 96_000)
            val actualHdr = (ManifestFileRust.flacFinalizeHeader(multiBlocks, 48_000, 96_000) as ManifestFileRust.HeaderResult.Ready).bytes
            assertArrayEquals(expectedHdr, actualHdr)
        }

        // All flacInit refusal messages match Kotlin verbatim.
        val badInits = listOf(
            box("ftyp", ByteArray(8)),
            box("moov", box("trak")),
            box("moov", box("trak", box("tkhd", u32(0), u32(0), u32(0), u32(1)))),
            box("moov", box("trak", box("tkhd", u32(0), u32(0), u32(0), u32(1)), box("mdia", box("mdhd", u32(0), u32(0), u32(0), u32(44_100))))),
            init(entry = "mp4a"),
            init(entry = ""),
            init(withDfla = false),
            init(info = ByteArray(10)),
        )
        for (bad in badInits) {
            val expectedMsg = runCatching { ManifestFile.flacInitKotlin(bad) }.exceptionOrNull()?.message
            val res = ManifestFileRust.flacInit(bad) as ManifestFileRust.FlacInitResult.Refused
            assertEquals(expectedMsg, res.message)
        }

        // Finalize zero ticks refusal.
        val zeroRes = ManifestFileRust.flacFinalizeHeader(listOf(0 to streamInfo), 44_100, 0L)
        assertEquals(
            runCatching { ManifestFile.flacFinalizeHeaderKotlin(listOf(0 to streamInfo), 44_100, 0L) }.exceptionOrNull()?.message,
            (zeroRes as ManifestFileRust.HeaderResult.Refused).message,
        )

        // > 8192 B segment exercises multi-chunk read_jbytes with partial final chunk.
        val bigSeg = segment(payloadSize = 9_517, ticks = 4096)
        val (expTicks, expRanges) = requireNotNull(ManifestFile.flacSegmentSamplesKotlin(bigSeg, 1, 0, 0))
        val actSamples = ManifestFileRust.flacSegmentSamples(bigSeg, 1, 0, 0) as ManifestFileRust.SamplesResult.Parsed
        assertEquals(expTicks, actSamples.ticks)
        assertEquals(expRanges.map { it.offset to it.size }, actSamples.ranges.map { it.offset to it.size })

        // Unreadable fragment (`base_data_offset` flag 0x1).
        val badSeg = segment(payloadSize = 32, ticks = 1024, baseDataOffsetFlag = true)
        assertNull(ManifestFile.flacSegmentSamplesKotlin(badSeg, 1, 0, 0))
        assertEquals(ManifestFileRust.SamplesResult.Unreadable, ManifestFileRust.flacSegmentSamples(badSeg, 1, 0, 0))

        // m4aSegmentRanges parity (incl. > 8192 B and styp/sidx-only segment).
        val expM4a = ManifestFile.m4aSegmentRangesKotlin(bigSeg)
        val actM4a = requireNotNull(ManifestFileRust.m4aSegmentRanges(bigSeg))
        assertEquals(expM4a.map { it.offset to it.size }, actM4a.map { it.offset to it.size })
        val onlyIdx = box("styp", "msdh".toByteArray()) + box("sidx", ByteArray(8))
        assertEquals(emptyList<Pair<Int, Int>>(), ManifestFileRust.m4aSegmentRanges(onlyIdx)!!.map { it.offset to it.size })
        checkNativeMode()
    }
}
