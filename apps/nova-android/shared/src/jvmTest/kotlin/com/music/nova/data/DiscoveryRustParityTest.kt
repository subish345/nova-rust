package com.music.nova.data

import com.music.nova.playback.smart.EnergySample
import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class DiscoveryRustParityTest {
    private val planner = DailyDiscoveryPlanner

    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("discovery"))
        }
    }

    @Test
    fun refreshAndPruningMatchAtBoundariesAndAfterClockChanges() {
        val day = 1_750_000_000_000L
        val random = Random(42)
        val times = listOf(
            emptyList(),
            listOf(day - 1, day),
            listOf(day + 30_000, day, day - 1),
            listOf(day, day, day),
            listOf(Long.MAX_VALUE),
            listOf(Long.MIN_VALUE, Long.MAX_VALUE - 1),
        ) + List(100) { List(random.nextInt(48)) { day + random.nextLong(-30_000L, 60_001L) } }
        for (history in times) {
            assertEquals(planner.pruneOldRefreshesKotlin(history, day), planner.pruneOldRefreshes(history, day))
            for (now in listOf(day - 1, day, day + 1_001, day + 59_999, day + 60_000, Long.MAX_VALUE, Long.MIN_VALUE)) {
                assertEquals(
                    planner.checkManualRefreshKotlin(now, day, history),
                    planner.checkManualRefresh(now, day, history),
                    "now=$now, history=$history",
                )
            }
        }
        checkNativeMode()
    }

    @Test
    fun listeningPatternMatchesForTiesThresholdsAndIrregularHistograms() {
        val random = Random(44)
        val histograms = listOf(
            emptyList(),
            List(23) { 1L },
            List(24) { 0L },
            List(24) { 1L },
            List(24) { if (it == 0 || it == 5) 10L else 0L },
            List(24) { if (it == 5) 34L else if (it in listOf(0, 12, 17)) 22L else 0L },
            List(24) { if (it == 5) Long.MAX_VALUE else 1L },
            List(25) { if (it == 24) 100L else 0L },
        ) + List(200) { List(24) { random.nextLong(0L, 100L) } }
        for (hours in histograms) {
            assertEquals(planner.deriveListeningPatternKotlin(hours), planner.deriveListeningPattern(hours))
        }
        checkNativeMode()
    }

    @Test
    fun acousticSummaryMatchesIncludingInvalidAnalysesAndIndependentWeights() {
        val random = Random(45)
        val tempos = listOf(0.0, 37.0, 40.0, 105.35, 240.0, 250.0, Double.POSITIVE_INFINITY, Double.NaN)
        val energy = listOf(-1.0, 0.0, 0.39, 0.98, 1.3, Double.NaN, Double.POSITIVE_INFINITY)
        val liked = setOf("0", "2", "7")
        repeat(200) {
            val tracks = List(random.nextInt(26)) { index ->
                TrackAnalysis(
                    status = if (random.nextInt(5) == 0) "" else TrackAnalysis.STATUS_READY,
                    trackId = index.toString(),
                    bpm = tempos.random(random),
                    energyCurve = List(random.nextInt(6)) { EnergySample(it.toDouble(), energy.random(random)) },
                )
            }
            assertEquals(
                planner.buildAcousticSummaryKotlin(tracks, liked),
                planner.buildAcousticSummary(tracks, liked),
            )
        }
        checkNativeMode()
    }
}
