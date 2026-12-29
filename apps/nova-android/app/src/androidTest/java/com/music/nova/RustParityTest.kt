package com.music.nova

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.music.nova.data.DailyDiscoveryPlanner
import com.music.nova.data.RefreshPolicyResult
import com.music.nova.data.lyrics.LrcLib
import com.music.nova.data.lyrics.toEnhancedLrc
import com.music.nova.data.lyrics.toLrc
import com.music.nova.playback.QueueWindow
import com.music.nova.playback.smart.EnergySample
import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.rust.NovaRust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.random.Random

/** Run on the packaged JNI library independently of the JVM parity tests. */
@RunWith(AndroidJUnit4::class)
class RustParityTest {
    @Test fun discovery() {
        val planner = DailyDiscoveryPlanner
        assertEquals(RefreshPolicyResult.Cooldown(59), planner.checkManualRefresh(1100L, 0L, listOf(100L)))
        assertEquals(listOf(10L, 10L), planner.pruneOldRefreshes(listOf(0L, 10L, 10L), 10L))
        assertEquals("Morning listener", planner.deriveListeningPattern(List(24) { if (it == 6) 8L else 0L }))
        val track = TrackAnalysis(
            trackId = "local", status = TrackAnalysis.STATUS_READY, bpm = 105.75,
            energyCurve = listOf(EnergySample(0.0, 0.75)),
        )
        val summary = requireNotNull(planner.buildAcousticSummary(listOf(track), setOf("local")))
        assertEquals(105.7, summary.avgBpm, 0.0)
        assertEquals(0.75, summary.avgEnergy, 0.0)
        assertTrue(NovaRust.wasUsed("discovery"))
    }

    @Test fun shuffleAndRestore() {
        val seed = 1234L
        val window = QueueWindow(10, seed).startAt(7, shuffle = true)
        val expected = listOf(7) + (0..9).filter { it != 7 }.shuffled(Random(seed))
        assertEquals(expected, window.order)
        val restored = QueueWindow.restore(window.snapshot())
        restored.extendTo(16)
        assertEquals(expected, restored.order.take(10))
        assertEquals((0..15).toList(), restored.order.sorted())
        assertTrue(NovaRust.wasUsed("queue"))
    }

    @Test fun lyricsRoundTrip() {
        val input = "[00:01.00]<R><00:01.00>🟣 <00:02.00>test<00:03.00>"
        val parsed = LrcLib.parseLrc(input)
        assertEquals(2, parsed.single().words.size)
        assertEquals("[00:01.00]🟣 test", parsed.toLrc())
        assertEquals(input, parsed.toEnhancedLrc())
        assertTrue(NovaRust.wasUsed("lrc"))
        assertTrue(NovaRust.wasUsed("lyrics"))
    }
}
