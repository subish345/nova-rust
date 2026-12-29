package com.music.nova

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.music.nova.data.DailyDiscoveryPlanner
import com.music.nova.data.RecommendationEngine
import com.music.nova.data.RefreshPolicyResult
import com.music.nova.data.lyrics.EnhancedLrc
import com.music.nova.data.lyrics.LrcLib
import com.music.nova.data.lyrics.toEnhancedLrc
import com.music.nova.data.lyrics.toLrc
import com.music.nova.data.model.PlaylistMove
import com.music.nova.data.model.Song
import com.music.nova.data.model.VersionTimeMap
import com.music.nova.data.model.playlistMoves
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

    @Test fun ranking() {
        val candidates = listOf(
            RecommendationEngine.TrackCandidate(Song("a0", "Song A0", "Artist A", null, isCatalogueSong = true), sourceOrder = 0, genres = listOf("rock")),
            RecommendationEngine.TrackCandidate(Song("a1", "Song A1", "Artist A", null, isCatalogueSong = true), sourceOrder = 1, genres = listOf("jazz")),
            RecommendationEngine.TrackCandidate(Song("b0", "Song B0", "Artist B", null, isCatalogueSong = true), sourceOrder = 2, genres = listOf("rock")),
            RecommendationEngine.TrackCandidate(Song("c0", "Song C0", "Artist C", null, isCatalogueSong = true), sourceOrder = 3, genres = listOf("pop")),
            RecommendationEngine.TrackCandidate(Song("d0", "Song D0", "Artist D", null, isCatalogueSong = true), sourceOrder = 4, genres = listOf("folk")),
        )
        val profile = RecommendationEngine.ListenerProfile(
            artists = listOf(RecommendationEngine.ArtistAffinity(name = "Artist A", plays = 3, totalMs = 300_000L)),
            favoriteGenres = mapOf("rock" to 0.5),
        )
        val ranked = RecommendationEngine.rankTracks(
            candidates = candidates,
            profile = profile,
            mode = RecommendationEngine.RankingMode.DISCOVERY,
            limit = 4,
            seed = 7L,
        )
        assertEquals(4, ranked.size)
        assertEquals(4, ranked.map { it.videoId }.toSet().size)
        // Artist A is familiar; DISCOVERY novelty rule prioritizes unfamiliar artists B, C, D first.
        assertEquals("a0", ranked.last().videoId)
        assertEquals(setOf("b0", "c0", "d0"), ranked.take(3).map { it.videoId }.toSet())
        assertTrue(NovaRust.wasUsed("ranking"))
    }

    @Test fun playlistOrder() {
        val moves = playlistMoves(listOf("a", "b", "c", "d"), listOf("d", "a", "b", "c"))
        assertEquals(listOf(PlaylistMove("d", "a")), moves)
        assertEquals(listOf(PlaylistMove("a", null)), playlistMoves(listOf("a", "b", "c"), listOf("b", "c", "a")))
        assertTrue(NovaRust.wasUsed("playlist_order"))
    }

    @Test fun versionMap() {
        val map = VersionTimeMap(
            listOf(
                VersionTimeMap.Segment(fromStartMs = 90_000L, toStartMs = 60_000L, durationMs = 60_000L),
                VersionTimeMap.Segment(fromStartMs = 10_000L, toStartMs = 0L, durationMs = 60_000L),
            ),
        )
        assertEquals(0L, map.map(3_000L))
        assertEquals(50_000L, map.map(60_000L))
        assertEquals(60_000L, map.map(80_000L))
        assertEquals(120_000L, map.map(200_000L))
        assertTrue(NovaRust.wasUsed("version_map"))
    }

    @Test fun lyricGaps() {
        val lines = EnhancedLrc.parse("[00:05.00]<00:05.00>hi\n[00:10.00]<00:10.00>bye")
        assertEquals(3, lines.size)
        assertTrue(lines.first().isGap)
        assertEquals(0L, lines.first().timeMs)
        assertEquals("hi", lines[1].text)
        assertEquals("bye", lines[2].text)
        assertTrue(NovaRust.wasUsed("lyric_gaps"))
    }
}
