package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class WebmTaggerRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native webm_tagger call ran", NovaRust.wasUsed("webm_tagger"))
        }
    }

    private val ebmlHeaderId = byteArrayOf(0x1A, 0x45, 0xDF.toByte(), 0xA3.toByte())
    private val segmentId = byteArrayOf(0x18, 0x53.toByte(), 0x80.toByte(), 0x67)

    private fun webm(segSize: ByteArray, bodyLen: Int, headerPayloadLen: Int = 4): ByteArray {
        val headerSize = if (headerPayloadLen <= 126) {
            byteArrayOf((0x80 or headerPayloadLen).toByte())
        } else {
            byteArrayOf(
                (0x40 or ((headerPayloadLen ushr 8) and 0x3F)).toByte(),
                (headerPayloadLen and 0xFF).toByte(),
            )
        }
        return ebmlHeaderId + headerSize + ByteArray(headerPayloadLen) + segmentId + segSize +
            ByteArray(bodyLen) { (it + 1).toByte() }
    }

    @Test
    fun unknownDefiniteLargeHeaderAndOverflowMatchKotlinByteForByte() {
        val unknown = byteArrayOf(0x01) + ByteArray(7) { 0xFF.toByte() }
        val files = listOf(
            webm(unknown, 32),
            webm(byteArrayOf(0x40, 20), 20),
            webm(byteArrayOf(0x40, 19), 20), // size mismatch -> unchanged
            webm(byteArrayOf((0x80 or 120).toByte()), 120), // 1-byte vint overflow -> unchanged
            // > 4096-byte EBML header exercises WebmTaggerRust's status [2] retry path.
            webm(unknown, 32, headerPayloadLen = 5000),
            ByteArray(12),
            ByteArray(24) { it.toByte() },
        )
        val cases = listOf(
            Triple("Title 🎵", "Artist", "Album") to Triple("[00:01.00]A\n[00:02.00]B", byteArrayOf(5, 4, 3), "[00:01.00]<00:01.00>A"),
            Triple(" \u00a0 ", "", null) to Triple("  ", ByteArray(0), null),
            Triple("", "", null) to Triple(null, byteArrayOf(1, 2), null),
        )
        for (file in files) {
            for ((meta, extra) in cases) {
                val expected = WebmTagger.tagKotlin(
                    file, meta.first, meta.second, meta.third, extra.first, extra.second, "image/x-é", extra.third,
                )
                val actual = WebmTagger.tag(
                    file, meta.first, meta.second, meta.third, extra.first, extra.second, "image/x-é", extra.third,
                )
                assertArrayEquals(expected, actual)
                if (expected === file) assertSame(file, actual)
            }
        }
        checkNativeMode()
    }

    @Test
    fun fuzzAndTruncatedInputsMatchKotlin() {
        val valid = webm(byteArrayOf(0x40, 20), 20)
        for (cut in listOf(0, 4, 8, 12, 16, valid.size - 1)) {
            val truncated = valid.copyOf(cut)
            assertSame(truncated, WebmTagger.tag(truncated, "T", "A", null, null, null, "image/jpeg"))
        }
        val random = Random(503)
        repeat(100) {
            val noise = random.nextBytes(random.nextInt(0, 128))
            assertArrayEquals(
                WebmTagger.tagKotlin(noise, "T", "A", "Alb", "L", byteArrayOf(1), "image/jpeg"),
                WebmTagger.tag(noise, "T", "A", "Alb", "L", byteArrayOf(1), "image/jpeg"),
            )
        }
        checkNativeMode()
    }
}
