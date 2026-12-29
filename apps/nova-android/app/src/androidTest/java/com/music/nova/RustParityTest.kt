package com.music.nova

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.music.nova.data.DailyDiscoveryPlanner
import com.music.nova.data.LocalGroups
import com.music.nova.data.RecommendationEngine
import com.music.nova.data.RefreshPolicyResult
import com.music.nova.data.sortedForAlbum
import com.music.nova.data.stats.BucketMath
import com.music.nova.data.stats.DayStats
import com.music.nova.data.stats.StoredBucket
import com.music.nova.data.stats.TrackEntry
import com.music.nova.data.lyrics.EnhancedLrc
import com.music.nova.data.lyrics.LrcLib
import com.music.nova.data.lyrics.LyricAlignment
import com.music.nova.data.lyrics.LyricLine
import com.music.nova.data.lyrics.LyricSyllable
import com.music.nova.data.lyrics.TtmlLyrics
import com.music.nova.data.lyrics.toEnhancedLrc
import com.music.nova.data.lyrics.toLrc
import com.music.nova.data.lyrics.withBackgroundVocals
import com.music.nova.data.model.PlaylistMove
import com.music.nova.data.model.QueueTier
import com.music.nova.data.model.Song
import com.music.nova.data.model.VersionTimeMap
import com.music.nova.data.model.playlistMoves
import com.music.nova.download.FlacTagger
import com.music.nova.download.ManifestFile
import com.music.nova.download.Mp4Sidx
import com.music.nova.download.Mp4Tagger
import com.music.nova.download.OfflineDash
import com.music.nova.download.WebmTagger
import com.music.nova.playback.EqualizerPreset
import com.music.nova.playback.QueueBuilder
import com.music.nova.playback.QueueTimeline
import com.music.nova.playback.QueueWindow
import com.music.nova.playback.manualCurve
import com.music.nova.playback.smart.CrossfadeMode
import com.music.nova.playback.smart.CurveWindow
import com.music.nova.playback.smart.EnergySample
import com.music.nova.playback.smart.LEVEL_FRAME_RATE
import com.music.nova.playback.smart.LoopMix
import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.playback.smart.TransitionTrackInfo
import com.music.nova.playback.smart.TransitionTier
import com.music.nova.playback.smart.assessTransitionTier
import com.music.nova.playback.smart.levelFromRms
import com.music.nova.playback.smart.planTransition
import com.music.nova.playback.smart.resolveMixOutAnchor
import com.music.nova.rust.NovaRust
import java.io.ByteArrayOutputStream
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

    @Test fun mp4Sidx() {
        fun u32(v: Long) = ByteArray(4) { (v shr (8 * (3 - it))).toByte() }
        fun box(type: String, vararg parts: ByteArray): ByteArray {
            val body = ByteArrayOutputStream().also { o -> parts.forEach(o::write) }.toByteArray()
            return u32(8L + body.size) + type.toByteArray(Charsets.ISO_8859_1) + body
        }
        val mdhd = box("mdhd", u32(0), u32(0), u32(0), u32(48_000), u32(0), u32(0))
        val tkhd = box("tkhd", u32(0), u32(0), u32(0), u32(1), u32(0), u32(0))
        val moov = box("moov", box("trak", tkhd, box("mdia", mdhd)), box("mvex", box("trex", u32(0), u32(1), u32(1), u32(0), u32(0), u32(0))))
        val trun = box("trun", u32(0x300), u32(1), u32(1536), u32(10))
        val moof = box("moof", box("traf", box("tfhd", u32(0x20000), u32(1)), box("tfdt", u32(0), u32(0)), trun))
        val input = box("ftyp", "iso6".toByteArray(), u32(0)) + moov + moof + box("mdat", ByteArray(10))
        val output = Mp4Sidx.ensure(input)
        assertTrue(output.size > input.size)
        assertTrue(Mp4Sidx.ensure(output) === output)
        assertTrue(NovaRust.wasUsed("mp4_sidx"))
    }

    @Test fun flacTagger() {
        val streamInfo = byteArrayOf(0x80.toByte(), 0, 0, 34) + ByteArray(34)
        val input = "fLaC".toByteArray(Charsets.US_ASCII) + streamInfo + ByteArray(16) { 7 }
        val output = FlacTagger.tag(input, "T", "A", "Alb", "[00:01.00]Hi", byteArrayOf(1, 2, 3), "image/jpeg")
        assertTrue(output.size > input.size)
        assertEquals(input.size - 16, requireNotNull(FlacTagger.header(input, "T", "A", null, null, null, "image/jpeg")).audioStart)
        assertTrue(NovaRust.wasUsed("flac_tagger"))
    }

    @Test fun webmTagger() {
        val ebml = byteArrayOf(0x1A, 0x45, 0xDF.toByte(), 0xA3.toByte(), 0x84.toByte(), 0, 0, 0, 0)
        val seg = byteArrayOf(0x18, 0x53.toByte(), 0x80.toByte(), 0x67, 0x01) + ByteArray(7) { 0xFF.toByte() }
        val input = ebml + seg + ByteArray(16) { it.toByte() }
        val output = WebmTagger.tag(input, "T", "A", null, "[00:01.00]Hi", byteArrayOf(4, 5), "image/png")
        assertTrue(output.size > input.size)
        assertTrue(NovaRust.wasUsed("webm_tagger"))
    }

    @Test fun mp4Tagger() {
        fun u32(v: Int) = byteArrayOf((v ushr 24).toByte(), (v ushr 16).toByte(), (v ushr 8).toByte(), v.toByte())
        fun box(type: String, payload: ByteArray) = u32(8 + payload.size) + type.toByteArray(Charsets.ISO_8859_1) + payload
        val stco = box("stco", ByteArray(4) + u32(1) + u32(64))
        val moov = box("moov", box("trak", box("mdia", box("minf", box("stbl", stco)))))
        val input = box("ftyp", ByteArray(8)) + moov + box("mdat", ByteArray(16))
        val output = Mp4Tagger.tag(input, "T", "A", "Alb", "[00:01.00]Hi", byteArrayOf(1, 2), false)
        assertTrue(output.size > input.size)
        assertTrue(Mp4Tagger.tag(input, "", "", null, null, null, false) === input)
        assertTrue(NovaRust.wasUsed("mp4_tagger"))
    }

    @Test fun offlineDash() {
        val mpd = """<MPD mediaPresentationDuration="PT8S"><Period><SegmentTemplate initialization="https://h/0.mp4?a=1&amp;b=2" media="https://h/${'$'}Number${'$'}.mp4" duration="4" timescale="1"/></Period></MPD>"""
        val plan = OfflineDash.parse(mpd)
        assertEquals(2, plan.media.size)
        assertEquals("https://h/0.mp4?a=1&b=2", plan.initialization)
        assertTrue(OfflineDash.playlist(plan).contains("#EXTINF:4.000,"))
        assertTrue(NovaRust.wasUsed("offline_dash"))
    }

    @Test fun manifestFile() {
        val (init, media) = ManifestFile.hlsSegments("#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\nseg-1.m4s\nseg-2.m4s\n")
        assertEquals("init.mp4", init)
        assertEquals(listOf("seg-1.m4s", "seg-2.m4s"), media)
        assertTrue(NovaRust.wasUsed("manifest_file"))
    }

    @Test fun transitionPolicy() {
        val a = TrackAnalysis(duration = 180.0, bpm = 120.0, beatConfidence = 0.85, mixOutTime = 174.0)
        val b = TrackAnalysis(duration = 180.0, bpm = 124.0, beatConfidence = 0.8)
        assertEquals(TransitionTier.BEATMATCHED, assessTransitionTier(a, b).tier)
        assertEquals(174.0, resolveMixOutAnchor(a).time, 0.0)
        assertTrue(NovaRust.wasUsed("transition_policy"))
    }

    @Test fun equalizerCurve() {
        val curve = manualCurve(EqualizerPreset.BASS_BOOST.bands)
        assertTrue(curve.preampDb < -3.0f && curve.preampDb > -6.0f)
        assertTrue(NovaRust.wasUsed("eq_curve"))
    }

    @Test fun syllableRuns() {
        val normalized = LyricSyllable.normalized(
            listOf(LyricSyllable(50L, 40L, 2, 4), LyricSyllable(10L, 20L, 0, 2)),
            length = 5,
        )
        assertEquals(
            listOf(LyricSyllable(10L, 20L, 0, 2), LyricSyllable(50L, 50L, 2, 5)),
            normalized,
        )
        val parsed = EnhancedLrc.parse("[00:01.00]<00:01.00>long <00:01.10>e<00:01.20>nough")
        assertEquals(listOf("long", "enough"), parsed.single().words.map { it.text })
        assertEquals(2, parsed.single().words[1].syllables.size)
        assertTrue(NovaRust.wasUsed("syllable_runs"))
    }

    @Test fun enhancedLrc() {
        assertEquals("&lt;fire 🔥&gt;", EnhancedLrc.decodeEntities("&amp;lt;fire &#x1F525;&amp;gt;"))
        val lines = EnhancedLrc.parse("[00:01.00]<00:01.00>don&#x27;t <00:01.40>stop")
        assertEquals("don't stop", lines.single().text)
        assertEquals(2, lines.single().words.size)
        assertTrue(NovaRust.wasUsed("enhanced_lrc"))
    }

    @Test fun lyricAlignments() {
        val ttml = """
            <tt><head><metadata>
              <ttm:agent type="person" xml:id="v1"/>
              <ttm:agent type="person" xml:id="v2"/>
              <ttm:agent type="group" xml:id="v1000"/>
            </metadata></head><body><div>
              <p begin="1.0" end="2.0" ttm:agent="v1">one</p>
              <p begin="2.0" end="3.0" ttm:agent="v2">two</p>
              <p begin="3.0" end="4.0" ttm:agent="v1000">all</p>
            </div></body></tt>
        """.trimIndent()
        val sides = TtmlLyrics.parse(ttml).filterNot { it.isGap }.map { it.alignment }
        assertEquals(listOf(LyricAlignment.Start, LyricAlignment.End, LyricAlignment.Start), sides)
        assertTrue(NovaRust.wasUsed("lyric_alignments"))
    }

    @Test fun backgroundVocals() {
        val line = listOf(LyricLine(1_000L, "lead words (echoed)")).withBackgroundVocals().single()
        assertEquals("lead words", line.text)
        assertEquals("(echoed)", line.background?.text)
        assertTrue(NovaRust.wasUsed("background_vocals"))
    }

    @Test fun loopMix() {
        val loud = levelFromRms(0.3).toFloat()
        fun track(bpm: Double, duration: Double) = TrackAnalysis(
            status = TrackAnalysis.STATUS_READY,
            duration = duration,
            bpm = bpm,
            beatInterval = 60.0 / bpm,
            beatConfidence = 0.85,
            downbeats = listOf(0.5),
            firstBeat = 0.5,
            levelWindows = listOf(
                CurveWindow(0.0, LEVEL_FRAME_RATE, FloatArray((duration * LEVEL_FRAME_RATE).toInt()) { loud }),
            ),
        )
        val plan = requireNotNull(
            LoopMix.plan(track(120.0, 200.0), 200.0, track(124.0, 180.0), 180.0, 0.0, emptyList(), emptyList()),
        )
        val clock = LoopMix.Clock(plan)
        assertEquals(clock.beats + clock.settleBeats + 1, clock.beatTimes.size)
        assertTrue(NovaRust.wasUsed("loop_mix"))
    }

    @Test fun queueTimeline() {
        val tiers = listOf(QueueTier.CONTEXT, QueueTier.USER_QUEUE, QueueTier.CONTEXT, QueueTier.AUTOPLAY)
        val plan = requireNotNull(QueueTimeline.computeJumpOrder(tiers, 0, 2))
        assertEquals(listOf(0, 2, 1, 3), plan.newOrderIndices)
        assertEquals(listOf(1), QueueTimeline.upcomingUserQueueIndices(tiers, 0))
        // Preserves restored order within each tier: USER_QUEUE [1], CONTEXT [2, 0], AUTOPLAY [3].
        assertEquals(listOf(1, 2, 0, 3), QueueTimeline.sectionedOrder(listOf(3, 2, 1, 0), tiers))
        assertEquals(listOf(1, 2, 0), QueueTimeline.avoidIdentityShuffle(listOf(0, 1, 2), listOf(0, 1, 2)))
        assertTrue(NovaRust.wasUsed("queue_timeline"))
    }

    @Test fun queueBuilder() {
        val anchor = Song("a", "Anchor", "Artist A", null, albumName = "Alb A")
        val tracks = listOf(
            Song("h", "Harsh", "Artist H", null, albumName = "Alb H"),
            Song("s", "Smooth", "Artist S", null, albumName = "Alb S"),
        )
        val map = mapOf(
            "a" to TrackAnalysis(trackId = "a", status = TrackAnalysis.STATUS_READY, bpm = 120.0, key = "C major", energyCurve = listOf(EnergySample(0.0, 0.5))),
            "h" to TrackAnalysis(trackId = "h", status = TrackAnalysis.STATUS_READY, bpm = 172.0, key = "F# major", energyCurve = listOf(EnergySample(0.0, 0.95))),
            "s" to TrackAnalysis(trackId = "s", status = TrackAnalysis.STATUS_READY, bpm = 122.0, key = "G major", energyCurve = listOf(EnergySample(0.0, 0.52))),
        )
        val ordered = QueueBuilder.orderForSmoothMix(anchor, tracks, map::get, 2)
        assertEquals(listOf("s", "h"), ordered.map { it.videoId })
        assertTrue(NovaRust.wasUsed("queue_builder"))
    }

    @Test fun transitionPlanner() {
        val a = TrackAnalysis(trackId = "a", status = TrackAnalysis.STATUS_READY, duration = 180.0, bpm = 120.0, beatInterval = 0.5, beatConfidence = 0.9, key = "C major", keyConfidence = 0.9)
        val b = TrackAnalysis(trackId = "b", status = TrackAnalysis.STATUS_READY, duration = 180.0, bpm = 122.0, beatInterval = 60.0 / 122.0, beatConfidence = 0.9, key = "G major", keyConfidence = 0.9)
        val plan = planTransition(
            analysis = a,
            nextAnalysis = b,
            currentTrack = TransitionTrackInfo("a", 180_000L, "Song A", "Artist A"),
            nextTrack = TransitionTrackInfo("b", 180_000L, "Song B", "Artist B"),
            currentTime = 100.0,
            duration = 180.0,
            mode = CrossfadeMode.SMART,
            advanced = true,
        )
        assertTrue(plan.markerVisible && !plan.blocked)
        assertTrue(NovaRust.wasUsed("transition_planner"))
    }

    @Test fun bucketMath() {
        val a = StoredBucket(
            version = 1,
            month = "2026-11",
            tracks = listOf(TrackEntry(id = "t1", title = "One", artist = "Artist", ms = 1_000L, plays = 2)),
            hours = List(24) { if (it == 5) 1_000L else 0L },
            days = mapOf(3 to 1_000L),
            trackDays = mapOf("2026-11-03" to DayStats(1_000L, 2)),
            moodCounts = mapOf("chill" to 1),
        )
        val b = StoredBucket(
            version = 3,
            month = "2026-11",
            tracks = listOf(TrackEntry(id = "t1", title = "One", artist = "Artist", ms = 400L, plays = 1)),
            hours = List(24) { if (it == 5) 400L else 0L },
            days = mapOf(3 to 400L),
            artistDays = emptyMap(),
            moodCounts = mapOf("chill" to 2),
        )
        val sum = BucketMath.plus(a, b)
        assertEquals(3, sum.version)
        assertEquals(1_400L, sum.tracks.single().ms)
        assertEquals(mapOf("chill" to 3), sum.moodCounts)
        val diff = BucketMath.minus(sum, a)
        assertEquals(3, diff.version)
        assertEquals(400L, diff.tracks.single().ms)
        assertTrue(diff.moodCounts.isEmpty())
        assertTrue(BucketMath.isEmpty(StoredBucket(month = "2026-11")))
        assertTrue(NovaRust.wasUsed("bucket_math"))
    }

    @Test fun localGroups() {
        val id = LocalGroups.albumPageId("local:downloads", "Live: At The Hall")
        assertEquals("local:downloads", LocalGroups.folderOf(id))
        val songs = listOf(
            Song("b", "B", "Artist", null, albumName = "A", trackNumber = 2, localPath = "/storage/emulated/0/Music/Rock/b.mp3"),
            Song("a", "A", "Artist", null, albumName = "A", trackNumber = 1, localPath = "/storage/emulated/0/Music/Rock/a.mp3"),
        )
        assertEquals(listOf("a", "b"), songs.sortedForAlbum().map { it.videoId })
        val folders = LocalGroups.foldersOf("local:all", songs)
        assertEquals(listOf("Rock"), folders.map { it.title })
        assertEquals(listOf("Music"), folders.map { it.subtitle })
        assertTrue(NovaRust.wasUsed("local_groups"))
    }
}
