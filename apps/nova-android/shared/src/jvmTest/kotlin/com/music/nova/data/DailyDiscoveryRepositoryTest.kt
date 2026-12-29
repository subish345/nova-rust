package com.music.nova.data

import com.music.nova.data.model.Song
import kotlinx.coroutines.runBlocking
import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class DailyDiscoveryRepositoryTest {

    private lateinit var tempDir: File
    @BeforeTest fun setUp() {
        tempDir = Files.createTempDirectory("daily-discovery-test").toFile()
    }

    @AfterTest fun tearDown() { tempDir.deleteRecursively() }

    private fun song(id: String, title: String, artist: String) =
        Song(videoId = id, title = title, artist = artist, thumbnailUrl = null)

    @Test fun coldStartCanGenerateAndRefreshOfflineWithOneLocalFile() = runBlocking {
        val repo = DailyDiscoveryRepository({tempDir})
        val file = song("content://media/37", "Test", "Artist").copy(
            localUri = "content://media/37", localPath = "/Music/test.flac", downloadFormat = "FLAC")
        val taste = DailyDiscoveryRepository.TasteInputs(catalog = listOf(file))
        val first = repo.loadOrRefresh(taste, false)
        assertEquals(DiscoverySource.STARTER_COLD_START, first.collection?.source)
        assertEquals(file.localUri, repo.loadState().cached!!.items.single().toPlayableSong().localUri)
        val refreshed = repo.loadOrRefresh(taste, false, true)
        assertEquals(file.localPath, refreshed.collection!!.items.single().toPlayableSong().localPath)
        assertEquals(DailyDiscoveryRepository.LoadStatus.Ready, refreshed.status)
    }

    @Test fun localMixAndFeedbackSurviveAnOfflineRestart() = runBlocking {
        fun openRepo() = DailyDiscoveryRepository(
            filesDirProvider = { tempDir },
            todayKeyProvider = { "2026-12-29" },
        )
        val track = song("content://media/37", "Variation 4", "Piano").copy(
            localUri = "content://media/37", downloadFormat = "FLAC",
        )
        val taste = DailyDiscoveryRepository.TasteInputs(catalog = listOf(track))
        val first = openRepo()
        first.loadOrRefresh(taste, isNetworkAvailable = false)
        val saved = first.recordFeedback(track, DiscoveryFeedbackAction.MORE_LIKE_THIS)

        val reopened = openRepo()
        val result = reopened.loadOrRefresh(taste, isNetworkAvailable = false)
        assertEquals(DailyDiscoveryRepository.LoadStatus.CachedOffline, result.status)
        assertEquals(saved.cached!!.generatedAtMs, result.collection!!.generatedAtMs)
        assertEquals(track.localUri, result.collection!!.items.single().toPlayableSong().localUri)
        assertEquals(saved.feedbackByVideoId, result.state.feedbackByVideoId)
        assertEquals(saved, reopened.loadState())
    }

    @Test fun personalizationUsesOnlySnapshotAndKeepsSameDayCache() = runBlocking {
        var day = "2026-12-01"
        val repo = DailyDiscoveryRepository({tempDir}, todayKeyProvider = {day})
        val tracks = (1..50).map { song("s$it", "Song $it", "Band $it") }
        val taste = DailyDiscoveryRepository.TasteInputs(
            listenerKey = "account",
            seedSongs = tracks.take(4),
            profile = RecommendationEngine.ListenerProfile(likedTrackIds = setOf("s3", "s4"), dislikedTrackIds = setOf("s1")),
            catalog = tracks + tracks)
        val first = repo.loadOrRefresh(taste, true).collection!!
        assertEquals(DiscoverySource.LOCAL_TASTE, first.source)
        assertTrue(first.items.size in 1..24)
        assertEquals(first.items.size, first.items.distinctBy { it.song.videoId }.size)
        assertTrue(first.items.none { it.aiCurated || it.song.videoId == "s1" })
        assertEquals(first, repo.loadOrRefresh(taste, true).collection)
        day = "2026-12-02"
        assertEquals(day, repo.loadOrRefresh(taste, false).collection?.dateKey)
    }

    @Test fun emptyOfflineLibraryDoesNotReuseAnotherListenersData() = runBlocking {
        val repo = DailyDiscoveryRepository({tempDir})
        val song = song("id", "Title", "Artist")
        val taste = DailyDiscoveryRepository.TasteInputs(listenerKey = "a", catalog = listOf(song))
        repo.loadOrRefresh(taste, true)
        repo.recordFeedback(song, DiscoveryFeedbackAction.LIKE)
        val result = repo.loadOrRefresh(DailyDiscoveryRepository.TasteInputs(listenerKey = "b"), false)
        assertNull(result.collection)
        assertTrue(result.state.feedbackByVideoId.isEmpty())
        assertEquals(DailyDiscoveryRepository.LoadStatus.OfflineNoCache, result.status)
    }

    @Test fun savedMixSurvivesEmptyPoolAndRefreshFailure() = runBlocking {
        val repo = DailyDiscoveryRepository({tempDir})
        val taste = DailyDiscoveryRepository.TasteInputs(catalog = listOf(song("a","Test","Artist")))
        val initial = repo.loadOrRefresh(taste, true)
        val fallback = repo.loadOrRefresh(taste.copy(catalog = emptyList()), false, true)
        assertEquals(initial.collection!!.items, fallback.collection?.items)
        assertTrue(fallback.state.refreshTimestampsMs.isEmpty())
    }

    @Test
    fun manualRefreshRateLimitsAndFeedbackClearDataWorkEndToEnd() = runBlocking {
        var now = 1_700_000_010_000L
        val dayStart = 1_700_000_000_000L
        val repo = DailyDiscoveryRepository(
            filesDirProvider = { tempDir },
            nowMsProvider = { now },
            todayKeyProvider = { "2026-11-26" },
            todayStartMsProvider = { dayStart },
        )
        val taste = DailyDiscoveryRepository.TasteInputs(
            listenerKey = "u-rate",
            catalog = (1..12).map { song("m-$it", "Track $it", "Artist $it") },
            profile = RecommendationEngine.ListenerProfile(),
        )

        val initial = repo.loadOrRefresh(taste, isNetworkAvailable = true)
        val firstTrack = initial.collection!!.items.first().song.toSong()

        // Manual refresh #1 succeeds
        now += 10_000L
        val ref1 = repo.loadOrRefresh(taste, isNetworkAvailable = true, forceRefresh = true)
        assertEquals(DailyDiscoveryRepository.LoadStatus.Ready, ref1.status)

        // Immediate retry within 60s hits cooldown
        now += 15_000L
        val cooldown = repo.loadOrRefresh(taste, isNetworkAvailable = true, forceRefresh = true)
        assertTrue(cooldown.status is DailyDiscoveryRepository.LoadStatus.RateLimited)
        assertFalse((cooldown.status as DailyDiscoveryRepository.LoadStatus.RateLimited).dailyLimitReached)

        // Feedback persists and removes NOT_INTERESTED from cached list
        val afterFeedback = repo.recordFeedback(firstTrack, DiscoveryFeedbackAction.NOT_INTERESTED, listOf("indie"))
        assertEquals(DiscoveryFeedbackAction.NOT_INTERESTED, afterFeedback.feedbackByVideoId[firstTrack.videoId]?.action)
        assertFalse(afterFeedback.cached!!.items.any { it.song.videoId == firstTrack.videoId })

        // Manual refreshes #2 and #3 succeed past cooldown; #4 hits daily cap
        now += 70_000L
        assertEquals(
            DailyDiscoveryRepository.LoadStatus.Ready,
            repo.loadOrRefresh(taste, isNetworkAvailable = true, forceRefresh = true).status,
        )
        now += 70_000L
        assertEquals(
            DailyDiscoveryRepository.LoadStatus.Ready,
            repo.loadOrRefresh(taste, isNetworkAvailable = true, forceRefresh = true).status,
        )
        now += 70_000L
        val capped = repo.loadOrRefresh(taste, isNetworkAvailable = true, forceRefresh = true)
        assertTrue(capped.status is DailyDiscoveryRepository.LoadStatus.RateLimited)
        assertTrue((capped.status as DailyDiscoveryRepository.LoadStatus.RateLimited).dailyLimitReached)

        // Clear all wipes persisted cache and feedback
        val cleared = repo.clearAllData()
        assertNull(cleared.cached)
        assertTrue(cleared.feedbackByVideoId.isEmpty())
    }
}
