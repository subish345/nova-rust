package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class SyllableRunsRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("syllable_runs"), "No native syllable_runs call ran")
        }
    }

    @Test
    fun normalizeBoundariesNegativeStartAndStableSortMatchKotlin() {
        val fixtures = listOf(
            emptyList(),
            listOf(LyricSyllable(0L, 100L, 0, 3)),
            // Two input parts, but only one survives filter -> empty.
            listOf(
                LyricSyllable(0L, 100L, 2, 2),
                LyricSyllable(10L, 50L, 1, 3),
            ),
            // Two input parts, none survive filter -> empty.
            listOf(
                LyricSyllable(0L, 100L, 5, 8),
                LyricSyllable(10L, 50L, 3, 1),
            ),
            // Negative startChar allowed, endMs clamped to startMs, stable tie on startChar.
            listOf(
                LyricSyllable(50L, 40L, 2, 4),
                LyricSyllable(10L, 20L, -2, 1),
                LyricSyllable(60L, 90L, 2, 5),
                LyricSyllable(99L, 100L, 4, 4),
                LyricSyllable(77L, 88L, 5, 6),
            ),
        )
        for (parts in fixtures) {
            assertEquals(
                LyricSyllable.normalizedKotlin(parts, 5),
                LyricSyllable.normalized(parts, 5),
            )
        }
        // Multi-chunk > 8192 bytes (> 1024 longs / > 2048 ints).
        val many = List(1_500) { i ->
            val start = (i * 2) % 1_000
            LyricSyllable(i.toLong(), i.toLong() + 10L, start, start + 2)
        }
        assertEquals(
            LyricSyllable.normalizedKotlin(many, 1_000),
            LyricSyllable.normalized(many, 1_000),
        )
        checkNativeMode()
    }

    @Test
    fun unspacedScriptsWhitespaceExplicitFlagAndSurrogatesMatchKotlin() {
        val cases = listOf(
            // English glued + blank separator + CJK Han + kana + CJK punctuation + full-width + Thai.
            listOf(
                TimedRun(0L, 100L, "long "),
                TimedRun(100L, 200L, "e"),
                TimedRun(200L, 350L, "nough\u00A0"),
                TimedRun(350L, 400L, "\u2003\u3000"),
                TimedRun(400L, 500L, "東"),
                TimedRun(500L, 600L, "京"),
                TimedRun(600L, 700L, "あ"),
                TimedRun(700L, 800L, "ア"),
                TimedRun(800L, 900L, "。"),
                TimedRun(900L, 1000L, "Ａ"),
                TimedRun(1000L, 1100L, "ก"),
                TimedRun(1100L, 1200L, "ข"),
            ),
            // No whitespace at all: splits when spacingIsExplicit=false, glues when true.
            listOf(
                TimedRun(100L, 50L, "e"),
                TimedRun(50L, 300L, "nough"),
            ),
            // Emoji + lone surrogates (UTF-16 offsets).
            listOf(
                TimedRun(0L, 100L, "🔥"),
                TimedRun(100L, 200L, "\uD800"),
                TimedRun(200L, 300L, "\uDC00 "),
                TimedRun(300L, 400L, "end"),
            ),
            // Non-whitespace control characters (0x0001) must NOT trim or glue.
            listOf(
                TimedRun(0L, 100L, "\u0001a"),
                TimedRun(100L, 200L, "b\u0002"),
            ),
        )
        for (runs in cases) {
            assertEquals(wordsFromRunsKotlin(runs, false), wordsFromRuns(runs, false))
            assertEquals(wordsFromRunsKotlin(runs, true), wordsFromRuns(runs, true))
        }
        checkNativeMode()
    }

    @Test
    fun multiChunkOver4096Utf16CharsMatchesKotlin() {
        val runs = List(600) { i ->
            val pad = if (i % 3 == 0) " " else ""
            TimedRun(i * 10L, i * 10L + 9L, "syl${i}xy$pad")
        }
        val totalChars = runs.sumOf { it.raw.length }
        assertTrue(totalChars > 4_096, "Expected > 4096 UTF-16 chars, got $totalChars")
        assertEquals(wordsFromRunsKotlin(runs, false), wordsFromRuns(runs, false))
        assertEquals(wordsFromRunsKotlin(runs, true), wordsFromRuns(runs, true))
        checkNativeMode()
    }

    @Test
    fun randomizedRunsMatchKotlin() {
        val random = Random(314)
        val alphabet = listOf("a", "b", " ", "\u00A0", "\u3000", "東", "あ", "ก", "Ａ", "。", "🔥", "\uD800")
        repeat(150) {
            val runs = List(random.nextInt(0, 20)) {
                val raw = buildString {
                    repeat(random.nextInt(0, 5)) { append(alphabet[random.nextInt(alphabet.size)]) }
                }
                val start = random.nextLong(-50L, 5_000L)
                val end = start + random.nextLong(-100L, 500L)
                TimedRun(start, end, raw)
            }
            val explicit = random.nextBoolean()
            assertEquals(wordsFromRunsKotlin(runs, explicit), wordsFromRuns(runs, explicit))
        }
        checkNativeMode()
    }
}
