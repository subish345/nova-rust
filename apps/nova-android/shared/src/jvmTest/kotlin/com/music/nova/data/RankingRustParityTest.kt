package com.music.nova.data

import com.music.nova.data.RecommendationEngine.RankingMode
import com.music.nova.data.RecommendationEngine.ScoredTrack
import com.music.nova.data.model.Song
import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue

class RankingRustParityTest {
    private val engine = RecommendationEngine

    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("ranking"), "No native ranking operation ran")
        }
    }

    private fun track(
        id: String,
        score: Double,
        artist: String = id,
        genre: String = "",
        familiar: Boolean = false,
        discovery: Boolean = false,
        unfamiliarArtist: Boolean = false,
    ): ScoredTrack = ScoredTrack(
        song = Song(id, "Title $id", artist, null, isCatalogueSong = true),
        score = score,
        isFamiliar = familiar,
        isDiscovery = discovery,
        isUnfamiliarArtist = unfamiliarArtist,
        primaryArtistKey = artist,
        primaryGenreKey = genre,
    )

    private fun checkOrder(
        scored: List<ScoredTrack>,
        mode: RankingMode,
        personalized: Boolean,
        limit: Int,
        label: String = "",
    ) {
        val expected = engine.orderScoredKotlin(scored, mode, personalized, limit)
        val actual = engine.orderScored(scored, mode, personalized, limit)
        assertEquals(
            expected.map { it.videoId },
            actual.map { it.videoId },
            "mode=$mode personalized=$personalized limit=$limit $label",
        )
    }

    @Test
    fun allModesPersonalizedFlagsAndLimitBoundariesMatchKotlin() {
        val pool = List(40) { i ->
            track(
                id = "t$i",
                score = (40 - i) * 0.25,
                artist = "a${i % 6}",
                genre = if (i % 5 == 0) "" else "g${i % 4}",
                familiar = i % 3 == 0,
                discovery = i % 3 == 1,
                unfamiliarArtist = i % 2 == 0,
            )
        }
        val limits = listOf(0, 1, 7, 8, 9, 12, 24, 36, 50, 100)
        for (mode in RankingMode.entries) {
            for (personalized in listOf(false, true)) {
                for (limit in limits) {
                    checkOrder(pool, mode, personalized, limit)
                }
            }
        }
        checkNativeMode()
    }

    @Test
    fun tiesSignedZeroNanInfAndEmptyLabelsMatchKotlin() {
        val specialScores = listOf(
            Double.NEGATIVE_INFINITY,
            -1.5,
            -0.0,
            0.0,
            0.0,
            2.5,
            Double.POSITIVE_INFINITY,
            Double.NaN,
            Double.fromBits(0xfff8_0000_0000_0000uL.toLong()),
            Double.fromBits(0x7ff0_0000_0000_0001uL.toLong()),
            Double.fromBits(0xfff0_0000_0000_0001uL.toLong()),
        )
        val tracks = specialScores.mapIndexed { i, score ->
            track(
                id = "s$i",
                score = score,
                artist = if (i % 3 == 0) "" else "a${i % 2}",
                genre = if (i % 2 == 0) "" else "g1",
                familiar = i % 4 == 0,
                discovery = i % 4 == 1,
                unfamiliarArtist = i % 3 == 1,
            )
        }
        for (mode in RankingMode.entries) {
            for (personalized in listOf(false, true)) {
                checkOrder(tracks, mode, personalized, tracks.size)
                checkOrder(tracks, mode, personalized, 50)
            }
        }
        // Pure empty-artist / empty-genre pool with exact ties
        val tied = List(12) { i -> track("e$i", score = 0.0, artist = "", genre = "") }
        checkOrder(tied, RankingMode.DISCOVERY, personalized = true, limit = 12, label = "all-empty")
        checkNativeMode()
    }

    @Test
    fun noveltyBoundaryAndBalancedPacingResetMatchKotlin() {
        // Exact 0.65 novelty boundary: 13 unfamiliar + 7 familiar + 1 extra familiar + 1 extra unfamiliar
        val boundary = buildList {
            for (i in 0 until 13) {
                add(track("u$i", 100.0 - i, artist = "ua$i", genre = "ug$i", unfamiliarArtist = true))
            }
            for (i in 0 until 7) {
                add(track("f$i", 50.0 - i, artist = "fa$i", genre = "fg$i", unfamiliarArtist = false))
            }
            add(track("f_extra", 20.0, artist = "fx", genre = "fgx", unfamiliarArtist = false))
            add(track("u_extra", 10.0, artist = "ux", genre = "ugx", unfamiliarArtist = true))
        }
        checkOrder(boundary, RankingMode.DISCOVERY, personalized = true, limit = 22, label = "exact-0.65")
        checkOrder(boundary, RankingMode.DISCOVERY, personalized = false, limit = 22, label = "cold-0.65")

        // Balanced familiar_run=2, discovery_run=3, neutral reset, and F|D precedence
        val pacing = listOf(
            track("f1", 10.0, artist = "a1", genre = "g1", familiar = true),
            track("f2", 9.0, artist = "a2", genre = "g2", familiar = true),
            track("f3", 8.0, artist = "a3", genre = "g3", familiar = true),
            track("n1", 7.0, artist = "a4", genre = "g4"),
            track("d1", 6.0, artist = "a5", genre = "g5", discovery = true),
            track("d2", 5.0, artist = "a6", genre = "g6", discovery = true),
            track("d3", 4.0, artist = "a7", genre = "g7", discovery = true),
            track("d4", 3.0, artist = "a8", genre = "g8", discovery = true),
            track("f4", 2.0, artist = "a9", genre = "g9", familiar = true),
        )
        for (mode in listOf(RankingMode.MOOD, RankingMode.SUPERMIX)) {
            checkOrder(pacing, mode, personalized = true, limit = 9, label = "pacing-on")
            checkOrder(pacing, mode, personalized = false, limit = 9, label = "pacing-off")
        }
        assertEquals(
            listOf("f1", "f2", "n1", "f3", "d1", "d2", "d3", "f4", "d4"),
            engine.orderScored(pacing, RankingMode.MOOD, personalized = true, limit = 9).map { it.videoId },
        )
        val combined = listOf(
            track("c_f", 5.0, artist = "a1", genre = "g1", familiar = true),
            track("c_fd", 4.0, artist = "a2", genre = "g2", familiar = true, discovery = true),
            track("c_f2", 3.0, artist = "a3", genre = "g3", familiar = true),
            track("c_d", 2.0, artist = "a4", genre = "g4", discovery = true),
        )
        assertEquals(
            listOf("c_f", "c_fd", "c_d", "c_f2"),
            engine.orderScored(combined, RankingMode.SUPERMIX, personalized = true, limit = 4).map { it.videoId },
        )
        checkOrder(combined, RankingMode.SUPERMIX, personalized = true, limit = 4, label = "fd-branch")

        // Genre="" preserves previous non-empty lastGenre
        val genrePool = listOf(
            track("g_a", 5.0, artist = "a1", genre = "rock"),
            track("g_b", 4.0, artist = "a2", genre = "rock"),
            track("g_empty", 3.0, artist = "a3", genre = ""),
            track("g_c", 2.0, artist = "a4", genre = "rock"),
            track("g_d", 1.0, artist = "a5", genre = "jazz"),
        )
        assertEquals(
            listOf("g_a", "g_empty", "g_d", "g_b", "g_c"),
            engine.orderScored(genrePool, RankingMode.TOP_PICK, personalized = true, limit = 5).map { it.videoId },
        )
        checkOrder(genrePool, RankingMode.TOP_PICK, personalized = true, limit = 5, label = "genre-zero")
        checkNativeMode()
    }

    @Test
    fun randomizedDifferentialFuzzMatchesKotlin() {
        val random = Random(20261229)
        val special = listOf(
            Double.NaN,
            Double.fromBits(0xfff8_0000_0000_0000uL.toLong()),
            Double.POSITIVE_INFINITY,
            Double.NEGATIVE_INFINITY,
            0.0,
            -0.0,
        )
        repeat(200) { iter ->
            val size = random.nextInt(0, 60)
            val artistPoolSize = random.nextInt(1, 10)
            val genrePoolSize = random.nextInt(1, 6)
            val scored = List(size) { i ->
                val score = when (random.nextInt(12)) {
                    0 -> special.random(random)
                    1 -> 0.5
                    else -> random.nextDouble(-2.0, 2.0)
                }
                val artist = if (random.nextInt(6) == 0) "" else "a${random.nextInt(artistPoolSize)}"
                val genre = if (random.nextInt(4) == 0) "" else "g${random.nextInt(genrePoolSize)}"
                track(
                    id = "r$i",
                    score = score,
                    artist = artist,
                    genre = genre,
                    familiar = random.nextBoolean(),
                    discovery = random.nextBoolean(),
                    unfamiliarArtist = random.nextBoolean(),
                )
            }
            val mode = RankingMode.entries.random(random)
            val personalized = random.nextBoolean()
            val limit = listOf(0, 1, 7, 8, 9, 12, 24, 36, 50, 80).random(random)
            checkOrder(scored, mode, personalized, limit, label = "iter=$iter")
        }
        checkNativeMode()
    }

    @Test
    fun rankTracksEndToEndAndNegativeLimitContract() {
        val candidates = List(20) { i ->
            RecommendationEngine.TrackCandidate(
                song = Song("vid-$i", "Song $i", "Artist ${i % 5}", null, isCatalogueSong = true),
                sourceOrder = i,
                genres = if (i % 3 == 0) listOf("indie") else listOf("jazz"),
                isNewRelease = i % 4 == 0,
            )
        }
        val profile = RecommendationEngine.ListenerProfile(
            artists = listOf(RecommendationEngine.ArtistAffinity(name = "Artist 0", plays = 5, totalMs = 600_000L)),
            favoriteGenres = mapOf("indie" to 0.8),
        )
        for (mode in RankingMode.entries) {
            val ranked = engine.rankTracks(candidates, profile, mode, nowMs = 1_000_000L, limit = 16, seed = 42L)
            assertEquals(ranked.size, ranked.map { it.videoId }.toSet().size)
            assertTrue(ranked.size <= 16)
            // Calling again with same seed must be deterministic
            assertEquals(
                ranked.map { it.videoId },
                engine.rankTracks(candidates, profile, mode, nowMs = 1_000_000L, limit = 16, seed = 42L).map { it.videoId },
            )
        }

        // Empty input returns emptyList even when limit < 0 (matches Kotlin line 772).
        assertEquals(emptyList(), engine.orderScored(emptyList(), RankingMode.TOP_PICK, true, -1))

        // Non-empty input with negative limit:
        // - required mode rejects invalid limit via NovaRust.runOrNull -> IllegalStateException
        // - kotlin / auto mode falls back to orderScoredKotlin -> IllegalArgumentException
        val nonEmpty = listOf(track("x", 1.0))
        when (System.getProperty("nova.rust.mode", "auto")) {
            "required" -> {
                assertFailsWith<IllegalStateException> {
                    RankingRust.order(nonEmpty, RankingMode.TOP_PICK, true, -1)
                }
                assertFailsWith<IllegalStateException> {
                    engine.orderScored(nonEmpty, RankingMode.TOP_PICK, true, -1)
                }
            }
            "kotlin" -> {
                assertNull(RankingRust.order(nonEmpty, RankingMode.TOP_PICK, true, -1))
                assertFailsWith<IllegalArgumentException> {
                    engine.orderScored(nonEmpty, RankingMode.TOP_PICK, true, -1)
                }
            }
            else -> {
                assertFailsWith<IllegalArgumentException> {
                    engine.orderScored(nonEmpty, RankingMode.TOP_PICK, true, -1)
                }
            }
        }
        checkNativeMode()
    }
}
