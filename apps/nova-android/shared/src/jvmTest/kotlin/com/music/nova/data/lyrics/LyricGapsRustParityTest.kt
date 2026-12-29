package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LyricGapsRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("lyric_gaps"), "No native lyric_gaps call ran")
        }
    }

    @Test
    fun introKnownEndBackgroundAndOverflowBoundariesMatchKotlin() {
        val fixtures = listOf(
            emptyList(),
            listOf(LyricLine(3_999L, "before intro threshold")),
            listOf(LyricLine(4_000L, "at intro threshold")),
            listOf(
                LyricLine(1_000L, "known", sungUntilMs = 2_000L),
                LyricLine(5_999L, "silence 3999", sungUntilMs = 7_000L),
                LyricLine(11_000L, "silence 4000", sungUntilMs = 11_000L), // end == time -> skip
                LyricLine(20_000L, "end<time", sungUntilMs = 19_000L),
                LyricLine(30_000L, "unknown end"),
                LyricLine(40_000L, "trailing", sungUntilMs = 42_000L),
            ),
            // Background extends line.endMs past lead's end, preventing a premature gap.
            listOf(
                LyricLine(
                    timeMs = 1_000L,
                    text = "lead",
                    sungUntilMs = 2_000L,
                    background = LyricLine(1_500L, "bg", sungUntilMs = 7_500L),
                ),
                LyricLine(10_000L, "next"),
            ),
            // Long wraparound: next.timeMs - line.endMs wraps positive.
            listOf(
                LyricLine(0L, "start", sungUntilMs = 10L),
                LyricLine(Long.MIN_VALUE, "wrap"),
            ),
        )
        for (lines in fixtures) {
            assertEquals(lines.withInstrumentalGapsKotlin(), lines.withInstrumentalGaps())
        }
        checkNativeMode()
    }

    @Test
    fun randomizedDocumentsMatchKotlin() {
        val random = Random(303)
        repeat(200) {
            val lines = List(random.nextInt(0, 25)) {
                val time = random.nextLong(-5_000L, 60_000L)
                val hasWords = random.nextInt(3) == 0
                val words = if (hasWords) {
                    listOf(LyricWord(time, time + random.nextLong(-500L, 5_000L), "w"))
                } else {
                    emptyList()
                }
                val sungUntil = if (!hasWords && random.nextBoolean()) {
                    time + random.nextLong(-500L, 5_000L)
                } else {
                    null
                }
                val background = if (random.nextInt(4) == 0) {
                    LyricLine(time, "bg", sungUntilMs = time + random.nextLong(0L, 12_000L))
                } else {
                    null
                }
                LyricLine(time, "line $it", words = words, sungUntilMs = sungUntil, background = background)
            }
            assertEquals(lines.withInstrumentalGapsKotlin(), lines.withInstrumentalGaps())
        }
        checkNativeMode()
    }
}
