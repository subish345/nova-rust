package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LyricAlignmentsRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("lyric_alignments"), "No native lyric_alignments call ran")
        }
    }

    @Test
    fun reservedVoicesGroupNullFlipAndF32BoundaryMatchKotlin() {
        val cases = listOf(
            emptyList<String?>() to emptyMap(),
            listOf(null, "", "v1000") to emptyMap(),
            // 17 right / 20 placed == 0.85f exact -> flips EVERYTHING including null & GROUP.
            (List(17) { "v2000" } + listOf("v1000", "v1000", "v1000", null, "")) to emptyMap(),
            // 16 right / 19 placed == 0.84210527f < 0.85f -> does NOT flip.
            (List(16) { "v2000" } + listOf("v1000", "v1000", "v1000", null)) to emptyMap(),
            // Explicit declaration overrides reserved IDs; unknown type acts like person.
            listOf("v1000", "v2000", "x", "x", "y") to mapOf("v1000" to "other", "v2000" to "group", "x" to "custom"),
            // Three-way conversation alternates on every singer change.
            listOf("a", "b", "c", "c", "a", "g", "b", null) to mapOf("g" to "group"),
        )
        for ((singers, types) in cases) {
            val expected = lineAlignmentsKotlin(singers, types)
            val actual = lineAlignments(singers, types)
            assertEquals(expected, actual)
        }
        // Verify null and GROUP lines actually flipped at exact 17/20 = 0.85f boundary.
        val flipped = lineAlignments(List(17) { "v2000" } + listOf("v1000", "v1000", "v1000", null), emptyMap())
        assertEquals(List(17) { LyricAlignment.Start } + List(4) { LyricAlignment.End }, flipped)
        checkNativeMode()
    }

    @Test
    fun multiChunkOver2048IntsAndRandomizedMatchKotlin() {
        // > 2048 ints (> 8192 bytes) to exercise chunked read_jints.
        val bigSingers = List(2_500) { i ->
            when (i % 7) {
                0 -> null
                1 -> "v1000"
                2 -> "v2000"
                3 -> "a"
                4 -> "b"
                5 -> "c"
                else -> ""
            }
        }
        assertEquals(
            lineAlignmentsKotlin(bigSingers, emptyMap()),
            lineAlignments(bigSingers, emptyMap()),
        )

        val random = Random(85)
        val voices = listOf(null, "", "v1", "v2", "v3", "v1000", "v2000")
        repeat(150) {
            val singers = List(random.nextInt(1, 30)) { voices[random.nextInt(voices.size)] }
            val types = buildMap {
                for (v in listOf("v1", "v2", "v3", "v1000", "v2000")) {
                    when (random.nextInt(4)) {
                        0 -> put(v, "person")
                        1 -> put(v, "group")
                        2 -> put(v, "other")
                    }
                }
            }
            assertEquals(lineAlignmentsKotlin(singers, types), lineAlignments(singers, types))
        }
        checkNativeMode()
    }
}
