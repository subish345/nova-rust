package com.music.nova.download

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class OfflineDashRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native offline_dash call ran", NovaRust.wasUsed("offline_dash"))
        }
    }

    private fun assertPlanEquals(expected: OfflineDash.Plan, actual: OfflineDash.Plan) {
        assertEquals(expected.initialization, actual.initialization)
        assertEquals(expected.media, actual.media)
        assertEquals(expected.seconds, actual.seconds)
    }

    private fun assertRefusalMatches(manifest: String) {
        val expected = runCatching { OfflineDash.parseKotlin(manifest) }.exceptionOrNull()?.message
        val actual = runCatching { OfflineDash.parse(manifest) }.exceptionOrNull()?.message
        assertEquals(expected, actual)
    }

    @Test
    fun parseMatchesKotlinAcrossRenditionsCaseRulesUnescapeAndLargeManifest() {
        val padding = "<!-- " + "x".repeat(9_013) + " -->"
        val manifests = listOf(
            // Multi-rendition tie-break keeps first max lossless rendition.
            """$padding<MPD mediaPresentationDuration="PT12S"><Period id="0">
                <Representation id="A" codecs="FLAC" bandwidth="500"><SegmentTemplate initialization="https://a/0?x=1&amp;lt;2&lt;&gt;&quot;&apos;&amp;" media="https://a/${'$'}Number${'$'}-${'$'}Number${'$'}.m4s" timescale="10" startNumber="5"><SegmentTimeline><S d="40" r="1"/><S d="25"/></SegmentTimeline></SegmentTemplate></Representation>
                <Representation id="B" codecs="alac" bandwidth="500"><SegmentTemplate initialization="https://b/0" media="https://b/${'$'}Number${'$'}.m4s" timescale="10"><SegmentTimeline><S d="10"/></SegmentTimeline></SegmentTemplate></Representation>
                </Period></MPD>""",
            // Lowercase `<period>` is NOT multi-period; negative `r` and `Int.MAX_VALUE` wrap to 0 repeats -> fallback duration.
            """<MPD mediaPresentationDuration="PT4S"><Period><period><SegmentTemplate initialization="init" media="${'$'}Number${'$'}.m4s" duration="2" timescale="1"><SegmentTimeline><S d="2" r="-1"/><S d="2" r="2147483647"/></SegmentTimeline></SegmentTemplate></period></Period></MPD>""",
            // `r` omitted means 1 segment; uppercase `D` ignored inside `<S>`.
            """<MPD><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s" timescale="44100"><SegmentTimeline><S D="999"/><S d="44100"/></SegmentTimeline></SegmentTemplate></Period></MPD>""",
            // No Representation element uses root manifest template.
            """<MPD mediaPresentationDuration="PT1H2M3.5S"><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s" duration="1000" timescale="1"/></Period></MPD>""",
            // Timescale NaN falls back to 1.0.
            """<MPD mediaPresentationDuration="PT5S"><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s" duration="2" timescale="NaN"/></Period></MPD>""",
        )
        for (manifest in manifests) {
            val expected = OfflineDash.parseKotlin(manifest)
            val actual = OfflineDash.parse(manifest)
            assertPlanEquals(expected, actual)
            assertEquals(OfflineDash.playlistKotlin(expected), OfflineDash.playlist(actual))
        }
        checkNativeMode()
    }

    @Test
    fun allRefusalMessagesMatchKotlinVerbatim() {
        val refusals = listOf(
            """<MPD><contentprotection/></MPD>""",
            """<MPD><Period id="0"></Period><Period id="1"></Period></MPD>""",
            """<MPD><Period></Period></MPD>""",
            """<MPD><Period><SegmentTemplate media="${'$'}Number${'$'}.m4s"/></Period></MPD>""",
            """<MPD><Period><SegmentTemplate initialization="i"/></Period></MPD>""",
            """<MPD><Period><SegmentTemplate initialization="i" media="${'$'}Time${'$'}.m4s"/></Period></MPD>""",
            """<MPD><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s"><SegmentTimeline><S D="10"/></SegmentTimeline></SegmentTemplate></Period></MPD>""",
            """<MPD mediaPresentationDuration="pt10s"><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s" duration="5"/></Period></MPD>""",
            """<MPD mediapresentationduration="PT10S"><Period><SegmentTemplate initialization="i" media="${'$'}Number${'$'}.m4s" duration="5"/></Period></MPD>""",
        )
        refusals.forEach(::assertRefusalMatches)
        checkNativeMode()
    }

    @Test
    fun playlistHalfUpRoundingAndLargeMultiChunkMatchKotlin() {
        val edgeSeconds = listOf(
            0.0,
            -0.0,
            0.00049,
            0.0004999999999999999,
            0.0005,
            1.0e-5,
            0.0625,
            0.3125,
            -0.0625,
            1.0004999999999997,
            1.0005,
            1.0015,
            1.0025,
            1.005,
            1.0095,
            1.0625,
            2.6755,
            9.9995,
            12345.6785,
            3.993832199546485,
            2.812925170068027,
            Double.POSITIVE_INFINITY,
        )
        val cases = listOf(
            edgeSeconds,
            emptyList(),
            listOf(1.0, Double.NaN, 2.5),
            // > 1024 doubles exercises multi-chunk read_jdoubles and > 8192 B write_jbytes (partial final chunk).
            List(1_157) { i -> (i % 97) * 0.0625 + 0.0005 },
        )
        for (secs in cases) {
            val plan = OfflineDash.Plan("i", List(secs.size) { "$it" }, secs)
            assertEquals(OfflineDash.playlistKotlin(plan), OfflineDash.playlist(plan))
        }
        checkNativeMode()
    }
}
