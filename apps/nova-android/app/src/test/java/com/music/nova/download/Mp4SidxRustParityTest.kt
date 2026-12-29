package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import kotlin.random.Random

class Mp4SidxRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native mp4_sidx call ran", NovaRust.wasUsed("mp4_sidx"))
        }
    }

    private fun u32(v: Long) = ByteArray(4) { (v shr (8 * (3 - it))).toByte() }
    private fun u64(v: Long) = ByteArray(8) { (v shr (8 * (7 - it))).toByte() }

    private fun box(type: String, vararg parts: ByteArray): ByteArray {
        val body = ByteArrayOutputStream().also { o -> parts.forEach(o::write) }.toByteArray()
        return u32(8L + body.size) + type.toByteArray(Charsets.ISO_8859_1) + body
    }

    private fun fmp4(
        fragments: Int,
        samplesEach: Int,
        sampleTicks: Long,
        v1Headers: Boolean = false,
        useTrexDefaults: Boolean = false,
        withDataOffset: Boolean = false,
    ): ByteArray {
        val mdhd = if (v1Headers) {
            box("mdhd", u32(0x01000000), u64(0), u64(0), u32(48_000), u64(0), u32(0))
        } else {
            box("mdhd", u32(0), u32(0), u32(0), u32(48_000), u32(0), u32(0))
        }
        val tkhd = if (v1Headers) {
            box("tkhd", u32(0x01000000), u64(0), u64(0), u32(1), u32(0), u64(0))
        } else {
            box("tkhd", u32(0), u32(0), u32(0), u32(1), u32(0), u32(0))
        }
        val trak = box("trak", tkhd, box("mdia", mdhd))
        val trex = box(
            "trex", u32(0), u32(1), u32(1),
            u32(if (useTrexDefaults) sampleTicks else 0),
            u32(if (useTrexDefaults) 10 else 0),
            u32(0),
        )
        val moov = box("moov", trak, box("mvex", trex))
        val out = ByteArrayOutputStream()
        out.write(box("ftyp", "iso6".toByteArray(), u32(0)))
        out.write(moov)
        repeat(fragments) { n ->
            val tfhd = box("tfhd", u32(0x20000), u32(1))
            val tfdt = if (v1Headers) {
                box("tfdt", u32(0x01000000), u64(n * samplesEach * sampleTicks + 123L))
            } else {
                box("tfdt", u32(0), u32(n * samplesEach * sampleTicks))
            }
            val trunFlags = (if (useTrexDefaults) 0 else 0x300) or (if (withDataOffset) 0x1 else 0)
            val samples = ByteArrayOutputStream().also { o ->
                if (!useTrexDefaults) {
                    repeat(samplesEach) { o.write(u32(sampleTicks)); o.write(u32(10)) }
                }
            }.toByteArray()
            val trunHeader = ByteArrayOutputStream().also { o ->
                o.write(u32(trunFlags.toLong()))
                o.write(u32(samplesEach.toLong()))
            }
            val placeholderTrun = box("trun", trunHeader.toByteArray() + (if (withDataOffset) u32(0) else ByteArray(0)) + samples)
            val moofPlaceholder = box("moof", box("traf", tfhd, tfdt, placeholderTrun))
            if (withDataOffset) {
                trunHeader.write(u32((moofPlaceholder.size + 8).toLong()))
            }
            val trun = box("trun", trunHeader.toByteArray() + samples)
            out.write(box("moof", box("traf", tfhd, tfdt, trun)))
            out.write(box("mdat", ByteArray(samplesEach * 10) { (n + it).toByte() }))
        }
        return out.toByteArray()
    }

    @Test
    fun validVariantsMatchKotlinByteForByte() {
        val cases = listOf(
            fmp4(1, 1, 1024),
            fmp4(3, 4, 1536, v1Headers = false),
            fmp4(4, 2, 2048, v1Headers = true),
            fmp4(2, 3, 960, useTrexDefaults = true),
            fmp4(2, 3, 960, withDataOffset = true),
        )
        for (input in cases) {
            assertArrayEquals(Mp4Sidx.ensureKotlin(input), Mp4Sidx.ensure(input))
        }
        checkNativeMode()
    }

    @Test
    fun alreadyIndexedUnsupportedTruncatedAndFuzzMatchKotlin() {
        val indexed = Mp4Sidx.ensureKotlin(fmp4(2, 4, 1536))
        assertSame(indexed, Mp4Sidx.ensure(indexed))

        val progressive = box("ftyp", "iso6".toByteArray(), u32(0)) + box("moov", box("trak"))
        assertSame(progressive, Mp4Sidx.ensure(progressive))

        val valid = fmp4(2, 4, 1536)
        for (cut in listOf(0, 1, 7, 8, 16, valid.size / 2, valid.size - 1)) {
            val truncated = valid.copyOf(cut)
            val expected = Mp4Sidx.ensureKotlin(truncated)
            val actual = Mp4Sidx.ensure(truncated)
            assertArrayEquals("cut=$cut", expected, actual)
            if (expected === truncated) assertSame("cut=$cut ref", truncated, actual)
        }

        val random = Random(501)
        repeat(100) {
            val noise = random.nextBytes(random.nextInt(0, 128))
            assertArrayEquals(Mp4Sidx.ensureKotlin(noise), Mp4Sidx.ensure(noise))
        }
        checkNativeMode()
    }
}
