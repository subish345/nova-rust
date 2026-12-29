package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LyricsRustParityTest {
    private fun checkBoth(lines: List<LyricLine>) {
        assertEquals(lines.toLrcKotlin(), lines.toLrc())
        assertEquals(lines.toEnhancedLrcKotlin(), lines.toEnhancedLrc())
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("lyrics"))
        }
    }

    @Test
    fun gapsAndEqualTimestampsMatchTheOriginalWriter() {
        checkBoth(emptyList())
        checkBoth(listOf(LyricLine(0, " unsynced "), LyricLine(-1, "\u0000")))
        checkBoth(
            listOf(
                LyricLine(6_000_009L, "100 minutes"),
                LyricLine(59_999, "first"),
                LyricLine(59_999, "second"),
                LyricLine(1, ""),
                LyricLine(-9, "  lead ", background = LyricLine(0, " answer\u00a0")),
            ),
        )
    }

    @Test
    fun overlappingVocalsAndUtf16SyllableOffsetsMatchTheOriginalWriter() {
        val word = LyricWord(
            1_050, 1_900, "🟣ab",
            listOf(LyricSyllable(1_050, 1_350, 0, 2), LyricSyllable(1_350, 1_900, 2, 4)),
        )
        val lead = LyricLine(1_000, word.text, listOf(word), alignment = LyricAlignment.End)
        val echo = LyricLine(1_100, "echo", listOf(LyricWord(1_100, 1_800, "echo")))
        checkBoth(listOf(lead))
        checkBoth(listOf(lead.copy(background = echo)))
        checkBoth(listOf(lead.copy(background = LyricLine(1_100, "answer", sungUntilMs = 2_500))))
        checkBoth(listOf(LyricLine(1_000, "plain", background = echo)))
    }

    @Test
    fun generatedMixedInputsMatchTheOriginalWriter() {
        val random = Random(1043)
        val samples = listOf("", " ", "🟣", "ക", "أ", "xy", "x\u0000y", "\u2007", "\u0085", "\u001c")
        fun voice(): LyricLine {
            val time = random.nextLong(-20, 100_000)
            val words = List(random.nextInt(4)) {
                val start = time + random.nextLong(-500, 500)
                LyricWord(start, start + random.nextLong(1_000), samples.random(random))
            }
            return LyricLine(
                time, samples.random(random), words,
                alignment = if (random.nextBoolean()) LyricAlignment.End else LyricAlignment.Start,
            )
        }
        repeat(100) {
            checkBoth(List(random.nextInt(24)) {
                voice().copy(background = if (random.nextBoolean()) voice() else null)
            })
        }
    }
}
