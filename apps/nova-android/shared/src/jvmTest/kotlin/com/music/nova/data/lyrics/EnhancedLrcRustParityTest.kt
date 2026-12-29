package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class EnhancedLrcRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("enhanced_lrc"), "No native enhanced_lrc call ran")
        }
    }

    @Test
    fun decodeEntitiesOrderLoneSurrogatesAndOverflowMatchKotlin() {
        val samples = listOf(
            "plain without amp",
            "a & b & c",
            "&amp;lt;",
            "&amp;gt;",
            "&amp;#x27;",
            "&amp;#65;",
            "&#x26;lt;",
            "&#x26;#65;",
            "&#x0026;#x27;",
            "&#38;amp;",
            "&apos;&quot;&nbsp;&lt;&gt;&amp;",
            "&#128293; &#x1F525; &#xD800; &#xDC00; &#55296;",
            "&#99999999999; &#x110000; &#x; &#; &#x12&#x41;",
            "&#x00000000041; &#00000000041;",
            "&#x27; &#X27; &NBSP;",
        )
        for (s in samples) {
            assertEquals(
                EnhancedLrc.decodeEntitiesKotlin(s),
                EnhancedLrc.decodeEntities(s),
                "mismatch for $s",
            )
        }
        // Multi-chunk > 4096 UTF-16 chars (> 8192 bytes) with entities throughout.
        val large = buildString {
            repeat(500) {
                append("don&apos;t &amp;lt;stop&amp;gt; &#x1F525; ")
            }
        }
        assertTrue(large.length > 4_096)
        assertEquals(
            EnhancedLrc.decodeEntitiesKotlin(large),
            EnhancedLrc.decodeEntities(large),
        )
        checkNativeMode()
    }

    @Test
    fun parseEdgeCasesTimestampsLineTerminatorsAndUnspacedScriptsMatchKotlin() {
        val fixtures = listOf(
            "",
            "[00:01.00]plain only\n[00:02.00]still plain",
            // Unsorted rows, stable sort on ties, 2-digit vs 3-digit fractions, colon separator, CRLF/CR.
            "[00:05.00]<00:04.50>e<00:04.60>nough \r\n" +
                "[00:02:05]<00:02:050>colon <00:02:20>word\r" +
                "[00:02.05]tie&#x27;s plain\n" +
                "[00:03.00]   \n" +
                "[00:04.00]<00:04.00>hi\u2028bad\n" +
                "[00:04.10]<00:04.10>hi\u0085bad\n" +
                "[00:04.20]<00:04.20>hi\u2029\n" + // trailing \u2029 trimmed before regex match!
                "[00:06.00]<00:06.0>badfrac\n" +
                "[00:06.00]<00:06.0000>badfrac4\n" +
                "[00:07.00]<00:07.00>&nbsp;<00:07.10>a&nbsp;b\n" +
                "[00:08.00]<00:08.00>東<00:08.20>京<00:08.40>ก\n" +
                "[00:09.00]<00:09.00>&#xD800;x<00:09.20>&#xDC00;y\n",
            // Word-stamped line whose decoded runs are all blank -> omitted.
            "[00:01.00]<00:01.00>&nbsp;\n[00:02.00]<00:02.00>ok",
            // Closing word gets TAIL_MS=800, earlier word runs to next line's timeMs.
            "[00:01.00]<00:01.10>one <00:01.30>two\n[00:03.00]<00:03.20>end",
        )
        for (lrc in fixtures) {
            assertEquals(EnhancedLrc.parseKotlin(lrc), EnhancedLrc.parse(lrc), "mismatch for:\n$lrc")
        }
        checkNativeMode()
    }

    @Test
    fun parseMultiChunkOver4096Utf16CharsMatchesKotlin() {
        val largeLrc = buildString {
            repeat(220) { i ->
                val sec = i % 60
                val min = i / 60
                val mm = min.toString().padStart(2, '0')
                val ss = sec.toString().padStart(2, '0')
                append("[$mm:$ss.00]<$mm:$ss.00>don&#x27;t <$mm:$ss.25>stop <$mm:$ss.50>e<$mm:$ss.65>nough \n")
            }
        }
        assertTrue(largeLrc.length > 4_096, "Expected > 4096 UTF-16 chars, got ${largeLrc.length}")
        assertEquals(EnhancedLrc.parseKotlin(largeLrc), EnhancedLrc.parse(largeLrc))
        checkNativeMode()
    }
}
