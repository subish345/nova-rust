package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust
import kotlin.math.roundToInt
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class LoopMixRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("loop_mix"), "No native loop_mix call ran")
        }
    }

    private fun levels(duration: Double, quiet: List<Pair<Double, Double>> = emptyList()): List<CurveWindow> {
        val frames = (duration * LEVEL_FRAME_RATE).roundToInt()
        val values = FloatArray(frames) { index ->
            val t = index / LEVEL_FRAME_RATE
            if (quiet.any { (a, b) -> t >= a && t < b }) 0f else levelFromRms(0.3).toFloat()
        }
        return listOf(CurveWindow(0.0, LEVEL_FRAME_RATE, values))
    }

    private fun analysis(
        bpm: Double,
        duration: Double,
        vocals: List<CurveWindow> = emptyList(),
        quiet: List<Pair<Double, Double>> = emptyList(),
        energy: List<EnergySample> = emptyList(),
        tailBeats: BeatSide? = null,
        headBeats: BeatSide? = null,
    ) = TrackAnalysis(
        status = TrackAnalysis.STATUS_READY,
        duration = duration,
        bpm = bpm,
        beatInterval = 60.0 / bpm,
        beatConfidence = 0.85,
        downbeats = listOf(0.5),
        firstBeat = 0.5,
        vocalWindows = vocals,
        levelWindows = levels(duration, quiet),
        energyCurve = energy,
        tailBeats = tailBeats,
        headBeats = headBeats,
    )

    @Test
    fun sungSpansStableSortAndBlankAnchorsMatchKotlin() {
        val lines = listOf(
            LoopMix.Line(10_000L, null, blank = false),
            LoopMix.Line(10_000L, 12_000L, blank = false),
            LoopMix.Line(16_000L, null, blank = true),
            LoopMix.Line(20_000L, 19_000L, blank = false), // end < time -> open line
            LoopMix.Line(30_000L, 35_000L, blank = false),
        )
        assertEquals(LoopMix.sungSpansKotlin(lines), LoopMix.sungSpans(lines))
        // Multi-chunk > 8192 bytes (> 1024 longs / > 8192 booleans? Use 8500 lines for boolean chunk boundary!).
        val bigLines = List(8_500) { i ->
            LoopMix.Line(
                timeMs = i * 500L,
                endMs = if (i % 3 == 0) null else i * 500L + 400L,
                blank = i % 11 == 0,
            )
        }
        assertEquals(LoopMix.sungSpansKotlin(bigLines), LoopMix.sungSpans(bigLines))
        checkNativeMode()
    }

    @Test
    fun maskStatsOverlappingWindowsLastFpsStrictGtAndMultiChunkMatchKotlin() {
        // Overlapping windows with distinct frame rates: last window with b > a sets fps.
        // Value 0.25f must NOT count as > 0.25.
        val overlapping = listOf(
            CurveWindow(0.0, 10.0, floatArrayOf(0.25f, 0.26f)),
            CurveWindow(0.0, 20.0, floatArrayOf(0.26f, 0.25f)),
        )
        assertEquals(
            LoopMix.maskStatsKotlin(overlapping, 0.0, 0.3),
            LoopMix.maskStats(overlapping, 0.0, 0.3),
        )
        assertEquals(
            LoopMix.maskStatsKotlin(overlapping, 0.0, 10.0),
            LoopMix.maskStats(overlapping, 0.0, 10.0),
        )
        // NaN bounds return null cleanly.
        assertNull(LoopMix.maskStats(overlapping, Double.NaN, 1.0))
        // Multi-chunk float array > 8192 bytes (> 2048 floats).
        val bigValues = FloatArray(3_000) { if (it % 40 == 0) 0.5f else 0.1f }
        val bigWin = listOf(CurveWindow(0.0, 100.0, bigValues))
        assertEquals(
            LoopMix.maskStatsKotlin(bigWin, 0.0, 30.0),
            LoopMix.maskStats(bigWin, 0.0, 30.0),
        )
        checkNativeMode()
    }

    @Test
    fun planClockRejectionsAndEdgeCasesMatchKotlin() {
        val clear = emptyList<LoopMix.Span>()
        val out = analysis(111.0, 200.0)
        val inn = analysis(169.0, 180.0)

        // Happy path + Clock exact bit parity + nativePlanWithClock combined result.
        val whyK = StringBuilder()
        val whyR = StringBuilder()
        val planK = assertNotNull(LoopMix.planKotlin(out, 200.0, inn, 180.0, 0.0, clear, clear, why = whyK))
        val planR = assertNotNull(LoopMix.plan(out, 200.0, inn, 180.0, 0.0, clear, clear, why = whyR))
        assertEquals(planK, planR)
        assertEquals(whyK.toString(), whyR.toString())

        val clock = LoopMix.Clock(planR)
        if (System.getProperty("nova.rust.mode") == "required") {
            val combined = assertNotNull(
                LoopMixRust.planWithClock(out, 200.0, inn, 180.0, 0.0, clear, clear, false, false),
            )
            assertEquals(planK, combined.plan)
            val combinedClock = assertNotNull(combined.clock)
            assertEquals(clock.settleBeats, combinedClock.settleBeats)
            assertEquals(clock.rampFrom, combinedClock.rampFrom)
            assertEquals(clock.rampTo, combinedClock.rampTo)
            assertTrue(clock.beatTimes.contentEquals(combinedClock.beatTimes))
        }

        // Music video rejection with exact `why`.
        val videoK = StringBuilder()
        val videoR = StringBuilder()
        assertNull(LoopMix.planKotlin(out, 200.0, inn, 180.0, 0.0, clear, clear, outVideo = true, why = videoK))
        assertNull(LoopMix.plan(out, 200.0, inn, 180.0, 0.0, clear, clear, outVideo = true, why = videoR))
        assertEquals(videoK.toString(), videoR.toString())

        // No grid rejection.
        val noGrid = out.copy(bpm = Double.NaN, beatInterval = 0.0)
        val ngK = StringBuilder()
        val ngR = StringBuilder()
        assertNull(LoopMix.planKotlin(noGrid, 200.0, inn, 180.0, 0.0, clear, clear, why = ngK))
        assertNull(LoopMix.plan(noGrid, 200.0, inn, 180.0, 0.0, clear, clear, why = ngR))
        assertEquals(ngK.toString(), ngR.toString())

        // Steep ramp rejection: 100 -> 141 BPM picks fold=1.0 (|ln(1.41)| < |ln(0.705)|);
        // ceil(1.5 * 41 / 2.5) = 25 > MAX_RAMP_BARS=24.
        val steepK = StringBuilder()
        val steepR = StringBuilder()
        assertNull(
            LoopMix.planKotlin(
                analysis(100.0, 200.0),
                200.0,
                analysis(141.0, 180.0),
                180.0,
                0.0,
                clear,
                clear,
                why = steepK,
            ),
        )
        assertNull(
            LoopMix.plan(
                analysis(100.0, 200.0),
                200.0,
                analysis(141.0, 180.0),
                180.0,
                0.0,
                clear,
                clear,
                why = steepR,
            ),
        )
        assertEquals(steepK.toString(), steepR.toString())

        // Rejection formatting with sung/quiet/unmasked counts + LYRICS skipping maskStats.
        val fullSung = listOf(LoopMix.Span(0.0, 200.0))
        val outRejK = StringBuilder()
        val outRejR = StringBuilder()
        assertNull(LoopMix.planKotlin(out, 200.0, inn, 180.0, 0.0, fullSung, clear, why = outRejK))
        assertNull(LoopMix.plan(out, 200.0, inn, 180.0, 0.0, fullSung, clear, why = outRejR))
        assertEquals(outRejK.toString(), outRejR.toString())

        // Tie-break nearest downbeat + energy fallback when levelWindows is empty.
        val downs = listOf(140.0, 148.0, 156.0, 164.0, 172.0, 180.0, 188.0, 196.0)
        val energy = List(400) { i -> EnergySample(i * 0.5, if (i in 280..395) 0.5 else 0.0) }
        val energyOut = analysis(120.0, 200.0, energy = energy, tailBeats = BeatSide(downs, downs, 120.0, 0.9))
            .copy(levelWindows = emptyList())
        assertEquals(
            LoopMix.planKotlin(energyOut, 200.0, inn, 180.0, 0.0, clear, clear),
            LoopMix.plan(energyOut, 200.0, inn, 180.0, 0.0, clear, clear),
        )

        // Open-line guessed tail checked via maskStats (`LYRICS_AND_MASK`).
        val openLines = (0 until 8).map { LoopMix.Line((140_000 + it * 8_000).toLong(), null, blank = false) }
        val openSpans = LoopMix.sungSpans(openLines)
        val quiet = (0 until 8).map { (140.0 + it * 8 + 3) to (140.0 + it * 8 + 8) }
        val vocVals = FloatArray(700) { i ->
            val t = 130.0 + i * 0.1
            if (quiet.any { (a, b) -> t >= a && t < b }) 0.05f else 0.8f
        }
        val maskOut = analysis(120.0, 200.0, vocals = listOf(CurveWindow(130.0, 10.0, vocVals)))
        assertEquals(
            LoopMix.planKotlin(maskOut, 200.0, inn, 180.0, 0.0, openSpans, clear),
            LoopMix.plan(maskOut, 200.0, inn, 180.0, 0.0, openSpans, clear),
        )

        // Standalone buildClock with fold = 0.5 and 2.0, plus exact 0.49999999999999994 rounding boundary.
        for (fold in listOf(0.5, 1.0, 2.0)) {
            val testPlan = planR.copy(fold = fold)
            val c = LoopMix.Clock(testPlan)
            assertEquals((LoopMix.SETTLE_BARS * 4 / fold).roundToInt(), c.settleBeats)
            assertEquals(c.beats + c.settleBeats + 1, c.beatTimes.size)
        }
        val magicFold = 8.0 / 0.49999999999999994
        val magicClock = LoopMix.Clock(planR.copy(fold = magicFold))
        assertEquals(0, magicClock.settleBeats)
        assertEquals(LoopMix.Check.LYRICS, planR.out.checkedBy)
        checkNativeMode()
    }
}
