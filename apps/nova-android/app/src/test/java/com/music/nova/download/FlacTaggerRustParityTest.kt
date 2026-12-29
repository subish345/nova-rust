package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class FlacTaggerRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native flac_tagger call ran", NovaRust.wasUsed("flac_tagger"))
        }
    }

    private fun block(type: Int, payload: ByteArray, last: Boolean = false): ByteArray =
        byteArrayOf(
            (type or if (last) 0x80 else 0).toByte(),
            (payload.size ushr 16).toByte(),
            (payload.size ushr 8).toByte(),
            payload.size.toByte(),
        ) + payload

    private val magic = "fLaC".toByteArray(Charsets.US_ASCII)

    private fun sampleFlac(): ByteArray =
        magic +
            block(0, ByteArray(34) { it.toByte() }) +
            block(3, ByteArray(18) { (it + 50).toByte() }) +
            block(1, ByteArray(64)) +
            block(4, ByteArray(12) { 9 }) +
            block(6, ByteArray(8) { 4 }, last = true) +
            ByteArray(128) { (it * 7).toByte() }

    @Test
    fun tagAndHeaderMatchKotlinByteForByte() {
        val flac = sampleFlac()
        val cases = listOf(
            arrayOf("Title", "Artist", "Album", "[00:01.00]Line 1\n[00:02.00]Line 2", byteArrayOf(1, 2, 3), "image/jpeg", "[00:01.00]<00:01.00>Hi"),
            arrayOf("  \u00a0\u2003 ", "", null, "   ", ByteArray(0), "image/png", null),
            arrayOf("Song 🎵", "கலைஞர்", "Álbum", null, byteArrayOf(9, 8, 7), "image/x-é", null),
            arrayOf("", "", null, null, ByteArray(0), "image/jpeg", "word-only"),
        )
        for (c in cases) {
            val title = c[0] as String
            val artist = c[1] as String
            val album = c[2] as String?
            val lyrics = c[3] as String?
            val cover = c[4] as ByteArray?
            val mime = c[5] as String
            val words = c[6] as String?

            val expectedTag = FlacTagger.tagKotlin(flac, title, artist, album, lyrics, cover, mime, words)
            val actualTag = FlacTagger.tag(flac, title, artist, album, lyrics, cover, mime, words)
            assertArrayEquals(expectedTag, actualTag)
            if (expectedTag === flac) assertSame(flac, actualTag)

            val expectedHdr = FlacTagger.headerKotlin(flac, title, artist, album, lyrics, cover, mime, words)
            val actualHdr = FlacTagger.header(flac, title, artist, album, lyrics, cover, mime, words)
            if (expectedHdr == null) {
                assertNull(actualHdr)
            } else {
                assertEquals(expectedHdr.audioStart, actualHdr!!.audioStart)
                assertArrayEquals(expectedHdr.metadata, actualHdr.metadata)
            }
        }
        checkNativeMode()
    }

    @Test
    fun invalidTruncatedNonStreamInfoAndFuzzMatchKotlin() {
        val flac = sampleFlac()
        for (cut in listOf(0, 3, 4, 8, 41, flac.size - 129)) {
            val prefix = flac.copyOf(cut)
            assertNull(FlacTagger.header(prefix, "T", "A", null, null, null, "image/jpeg"))
            assertSame(prefix, FlacTagger.tag(prefix, "T", "A", null, null, null, "image/jpeg"))
        }
        val badFirst = magic + block(1, ByteArray(4), last = true)
        assertSame(badFirst, FlacTagger.tag(badFirst, "T", "A", null, null, null, "image/jpeg"))

        val random = Random(502)
        repeat(100) {
            val noise = random.nextBytes(random.nextInt(0, 128))
            assertArrayEquals(
                FlacTagger.tagKotlin(noise, "T", "A", "Alb", "L", byteArrayOf(1), "image/jpeg"),
                FlacTagger.tag(noise, "T", "A", "Alb", "L", byteArrayOf(1), "image/jpeg"),
            )
        }
        checkNativeMode()
    }
}
