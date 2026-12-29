package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class Mp4TaggerRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native mp4_tagger call ran", NovaRust.wasUsed("mp4_tagger"))
        }
    }

    private fun u32(v: Int) = byteArrayOf(
        (v ushr 24).toByte(),
        (v ushr 16).toByte(),
        (v ushr 8).toByte(),
        v.toByte(),
    )

    private fun u64(v: Long) = ByteArray(8) { (v ushr (8 * (7 - it))).toByte() }

    private fun box(type: String, payload: ByteArray): ByteArray =
        u32(8 + payload.size) + type.toByteArray(Charsets.ISO_8859_1) + payload

    private fun extBox(type: String, payload: ByteArray): ByteArray =
        u32(1) + type.toByteArray(Charsets.ISO_8859_1) + u64(16L + payload.size) + payload

    private fun raw0Box(type: String, payload: ByteArray): ByteArray =
        u32(0) + type.toByteArray(Charsets.ISO_8859_1) + payload

    private fun mp4WithStco(mdatSize: Int, stcoEntries: List<Int>, negCount: Boolean = false): ByteArray {
        val ftyp = box("ftyp", ByteArray(8))
        val count = if (negCount) -1 else stcoEntries.size
        val stcoPayload = ByteArray(8) + u32(count) +
            stcoEntries.fold(ByteArray(0)) { acc, v -> acc + u32(v) }
        val moov = box("moov", box("trak", box("mdia", box("minf", box("stbl", box("stco", stcoPayload))))))
        val mdat = box("mdat", ByteArray(mdatSize) { (it * 13 + 3).toByte() })
        return ftyp + moov + mdat
    }

    private fun mp4WithCo64(
        offsets: List<Long>,
        extMoov: Boolean = false,
        raw0Moov: Boolean = false,
        mdatSize: Int = 32,
    ): ByteArray {
        val ftyp = box("ftyp", ByteArray(8))
        val co64Payload = ByteArray(8) + u32(offsets.size) +
            offsets.fold(ByteArray(0)) { acc, v -> acc + u64(v) }
        val trak = box("trak", box("mdia", box("minf", box("stbl", box("co64", co64Payload)))))
        val moov = when {
            raw0Moov -> raw0Box("moov", trak)
            extMoov -> extBox("moov", trak)
            else -> box("moov", trak)
        }
        return if (raw0Moov) ftyp + moov else ftyp + moov + box("mdat", ByteArray(mdatSize) { (it + 5).toByte() })
    }

    @Test
    fun stcoCo64ExtRaw0PngAndUnicodeMatchKotlinByteForByte() {
        val files = listOf(
            mp4WithStco(64, listOf(0, 120, 150)),
            mp4WithStco(32, emptyList(), negCount = true),
            mp4WithCo64(listOf(10L, 128L, 0x8000_0000_0000_0100uL.toLong())),
            mp4WithCo64(listOf(128L), extMoov = true),
            mp4WithCo64(listOf(128L), raw0Moov = true),
            // > 8192 bytes exercises multi-chunk read_jbytes / write_jbytes with partial final chunk.
            mp4WithStco(19_003, listOf(100, 19_000)),
        )
        val largeCover = ByteArray(9_517) { (it * 31 + 7).toByte() }
        val cases = listOf(
            arrayOf("Title 🎵", "கலைஞர்", "Álbum", "[00:01.00]Line1\n[00:02.00]Line2", byteArrayOf(1, 2, 3), false, "[00:01.00]<00:01.00>Hi<00:02.00>"),
            arrayOf("Title PNG", "Artist", null, null, largeCover, true, null),
            arrayOf("  \u00a0\u2003 ", "", null, "   ", ByteArray(0), false, null),
            arrayOf("", "", null, null, ByteArray(0), false, "word-only"),
        )
        for (file in files) {
            for (c in cases) {
                val title = c[0] as String
                val artist = c[1] as String
                val album = c[2] as String?
                val lyrics = c[3] as String?
                val cover = c[4] as ByteArray?
                val isPng = c[5] as Boolean
                val words = c[6] as String?
                val expected = Mp4Tagger.tagKotlin(file, title, artist, album, lyrics, cover, isPng, words)
                val actual = Mp4Tagger.tag(file, title, artist, album, lyrics, cover, isPng, words)
                assertArrayEquals(expected, actual)
                if (expected === file) assertSame(file, actual)
            }
        }
        checkNativeMode()
    }

    @Test
    fun truncatedTablesNoMoovAndFuzzReturnExactParity() {
        val truncatedStco = box("ftyp", ByteArray(8)) +
            box("moov", box("trak", box("mdia", box("minf", box("stbl", box("stco", ByteArray(4) + u32(99)))))))
        assertSame(truncatedStco, Mp4Tagger.tag(truncatedStco, "T", "A", null, null, null, false))

        val truncatedCo64 = box("ftyp", ByteArray(8)) +
            box("moov", box("trak", box("mdia", box("minf", box("stbl", box("co64", ByteArray(4) + u32(50)))))))
        assertSame(truncatedCo64, Mp4Tagger.tag(truncatedCo64, "T", "A", null, null, null, false))

        val valid = mp4WithStco(64, listOf(120))
        for (cut in listOf(0, 4, 8, 16, 24, valid.size / 2, valid.size - 1)) {
            val prefix = valid.copyOf(cut)
            val expected = Mp4Tagger.tagKotlin(prefix, "T", "A", "Alb", "L", byteArrayOf(1), false)
            val actual = Mp4Tagger.tag(prefix, "T", "A", "Alb", "L", byteArrayOf(1), false)
            assertArrayEquals("cut=$cut", expected, actual)
            if (expected === prefix) assertSame("cut=$cut ref", prefix, actual)
        }

        val random = Random(510)
        repeat(100) {
            val noise = random.nextBytes(random.nextInt(0, 128))
            assertArrayEquals(
                Mp4Tagger.tagKotlin(noise, "T", "A", "Alb", "L", byteArrayOf(1, 2), true),
                Mp4Tagger.tag(noise, "T", "A", "Alb", "L", byteArrayOf(1, 2), true),
            )
        }
        checkNativeMode()
    }
}
