package com.music.nova.playback

import com.music.nova.data.model.Song
import com.music.nova.playback.smart.CurveWindow
import com.music.nova.playback.smart.EnergySample
import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class QueueBuilderRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("queue_builder"), "No native queue_builder call ran")
        }
    }

    private fun song(id: String, artist: String, album: String?) =
        Song(videoId = id, title = "Track $id", artist = artist, thumbnailUrl = null, albumName = album)

    private fun analysis(
        id: String,
        bpm: Double,
        key: String,
        energies: List<EnergySample>,
        levels: List<CurveWindow> = emptyList(),
        status: String = TrackAnalysis.STATUS_READY,
    ) = TrackAnalysis(
        trackId = id,
        status = status,
        duration = 200.0,
        bpm = bpm,
        beatInterval = if (bpm > 0.0) 60.0 / bpm else 0.0,
        beatConfidence = 0.9,
        key = key,
        keyConfidence = 0.9,
        energyCurve = energies,
        levelWindows = levels,
    )

    @Test
    fun nanInfTiesNegativeEnergyLevelWindowFallbackAndPoolPenaltyMatchKotlin() {
        val anchor = song("anchor", "Artist A", "Album A")
        val tracks = listOf(
            song("t0", "Artist B", "Album B"),
            song("t1", "Artist A", "Album A"),
            song("t2", "Artist C", " "),
            song("t3", "Artist D", null),
            song("t4", "Artist E", "album a"),
            song("t5", "Artist F", "Album F"),
        )
        val map = mapOf(
            "anchor" to analysis("anchor", 120.0, "C major", listOf(EnergySample(0.0, -0.2))),
            "t0" to analysis("t0", Double.NaN, "8B", listOf(EnergySample(0.0, Double.NaN))),
            // Pre-existing Kotlin TransitionPolicyKt.alignTempoOctave loops forever on +Inf BPM;
            // keep +Inf on energy for Kotlin-vs-Rust parity and guard +Inf BPM to required (Rust) mode.
            "t1" to analysis("t1", 0.0, "C♯m", emptyList(), listOf(CurveWindow(0.0, 10.0, floatArrayOf(0.4f, 0.8f)))),
            "t2" to analysis("t2", 240.0, "9B", listOf(EnergySample(0.0, Double.POSITIVE_INFINITY))),
            "t3" to analysis("t3", 120.0, "unknown", emptyList(), status = "pending"),
            "t4" to analysis("t4", 125.0, "D♭ major", listOf(EnergySample(0.0, 0.1))),
            "t5" to analysis("t5", 132.0, "7A", listOf(EnergySample(0.0, -0.5))),
        )
        for (limit in listOf(-2, 0, 1, 3, 6, 10)) {
            assertEquals(
                QueueBuilder.orderForSmoothMixKotlin(anchor, tracks, map::get, limit),
                QueueBuilder.orderForSmoothMix(anchor, tracks, map::get, limit),
            )
            assertEquals(
                QueueBuilder.orderForSmoothMixKotlin(null, tracks, map::get, limit),
                QueueBuilder.orderForSmoothMix(null, tracks, map::get, limit),
            )
        }
        // All-NaN / negative-Inf BPM pool matches Kotlin without triggering +Inf loop.
        val nanTracks = listOf(song("n0", "", null), song("n1", "", null), song("n2", "", null))
        val nanMap = mapOf(
            "n0" to analysis("n0", Double.NaN, "", listOf(EnergySample(0.0, Double.POSITIVE_INFINITY))),
            "n1" to analysis("n1", Double.NEGATIVE_INFINITY, "", listOf(EnergySample(0.0, Double.NEGATIVE_INFINITY))),
            "n2" to analysis("n2", Double.NaN, "", emptyList()),
        )
        assertEquals(
            QueueBuilder.orderForSmoothMixKotlin(nanTracks[0], nanTracks, nanMap::get, 3),
            QueueBuilder.orderForSmoothMix(nanTracks[0], nanTracks, nanMap::get, 3),
        )
        // Rust align_tempo_octave guards !is_finite(), so +Inf BPM terminates cleanly in native mode.
        if (System.getProperty("nova.rust.mode") == "required") {
            val infBpmMap = mapOf(
                "n0" to analysis("n0", Double.POSITIVE_INFINITY, "", emptyList()),
                "n1" to analysis("n1", Double.NaN, "", emptyList()),
                "n2" to analysis("n2", Double.NEGATIVE_INFINITY, "", emptyList()),
            )
            // With anchor n0 (+Inf BPM), n0 scores NaN while n1 (NaN BPM) skips the BPM branch and scores -0.03.
            assertEquals(
                listOf("n1", "n0", "n2"),
                QueueBuilder.orderForSmoothMix(nanTracks[0], nanTracks, infBpmMap::get, 3).map { it.videoId },
            )
        }
        checkNativeMode()
    }

    @Test
    fun multiChunkOver1024DoublesMatchesKotlin() {
        val random = Random(99)
        val keys = listOf("C major", "A minor", "G major", "8B", "9A", "D♭ major", "F♯ minor", "")
        val tracks = List(1_100) { i ->
            song("m$i", "Artist ${i % 25}", "Album ${i % 40}")
        }
        val map = tracks.associate { s ->
            val bpm = if (random.nextInt(10) == 0) 0.0 else random.nextDouble(65.0, 195.0)
            s.videoId to analysis(
                s.videoId,
                bpm,
                keys[random.nextInt(keys.size)],
                listOf(EnergySample(0.0, random.nextDouble(-0.1, 1.0))),
            )
        }
        val anchor = tracks.first()
        assertEquals(
            QueueBuilder.orderForSmoothMixKotlin(anchor, tracks, map::get, 40),
            QueueBuilder.orderForSmoothMix(anchor, tracks, map::get, 40),
        )
        checkNativeMode()
    }
}
