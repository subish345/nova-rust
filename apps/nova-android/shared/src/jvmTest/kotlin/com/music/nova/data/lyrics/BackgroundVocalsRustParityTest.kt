package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class BackgroundVocalsRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("background_vocals"), "No native background_vocals call ran")
        }
    }

    @Test
    fun edgeCasesUtf16OffsetsBlankLeadNestedAndNoLetterOrDigitMatchKotlin() {
        val lines = listOf(
            LyricLine(0L, ""),
            LyricLine(1_000L, "lead words (echoed)"),
            LyricLine(2_000L, "   (only whitespace before)"),
            LyricLine(3_000L, "  lead\u00A0(echo)"),
            LyricLine(4_000L, "(entirely bracketed)"),
            LyricLine(5_000L, "lead (echo (twice))"),
            LyricLine(6_000L, "lead (!)"),
            LyricLine(7_000L, "lead (α)"), // Greek letter (isLetterOrDigit true on JVM/ART)
            LyricLine(8_000L, "lead (echo) "),
            LyricLine(
                9_000L,
                "already (split)",
                background = LyricLine(9_100L, "(real)"),
            ),
            // Word-synced with 2-unit emoji before bracket (UTF-16 offset = 3).
            LyricLine(
                10_000L,
                "🔥 (echo)",
                words = listOf(
                    LyricWord(10_000L, 10_400L, "🔥"),
                    LyricWord(10_500L, 11_000L, "(echo)"),
                ),
            ),
            // Mid-word bracket -> left alone.
            LyricLine(
                12_000L,
                "still wait(ing)",
                words = listOf(
                    LyricWord(12_000L, 12_400L, "still"),
                    LyricWord(12_500L, 13_000L, "wait(ing)"),
                ),
            ),
            // Line-synced retains sungUntilMs on background.
            LyricLine(14_000L, "lead (answer)", sungUntilMs = 17_000L),
            // Unmatched extra '(' before closing pair.
            LyricLine(18_000L, "lead ((echo)"),
            // Lone surrogate inside bracket -> no letter/digit, left alone.
            LyricLine(19_000L, "lead (\uD800)"),
            // Word-synced where split index would be 0 (never happens because open > 0, test non-matching offset).
            LyricLine(
                20_000L,
                "a  (b)",
                words = listOf(
                    LyricWord(20_000L, 20_200L, "a"),
                    LyricWord(20_300L, 20_500L, "(b)"),
                ),
            ),
        )
        assertEquals(lines.withBackgroundVocalsKotlin(), lines.withBackgroundVocals())
        checkNativeMode()
    }

    @Test
    fun multiChunkOver4096Utf16CharsMatchesKotlin() {
        val lines = List(260) { i ->
            val text = "line number $i with extra padding text (echo $i)"
            val parts = text.split(' ')
            LyricLine(
                timeMs = i * 1_000L,
                text = text,
                words = if (i % 2 == 0) {
                    parts.mapIndexed { wi, w -> LyricWord(i * 1_000L + wi * 100L, i * 1_000L + wi * 100L + 90L, w) }
                } else {
                    emptyList()
                },
            )
        }
        val totalChars = lines.sumOf { it.text.length }
        assertTrue(totalChars > 4_096, "Expected > 4096 UTF-16 chars, got $totalChars")
        assertEquals(lines.withBackgroundVocalsKotlin(), lines.withBackgroundVocals())
        checkNativeMode()
    }
}
