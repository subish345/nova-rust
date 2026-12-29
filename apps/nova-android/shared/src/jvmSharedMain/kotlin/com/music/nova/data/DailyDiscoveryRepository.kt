package com.music.nova.data

import com.music.nova.data.model.Song
import com.music.nova.data.model.normalizedArtistName
import com.music.nova.playback.smart.AnalysisStore
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import java.io.File
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.time.LocalDate
import java.time.ZoneId

/** Device-only ranking. The caller supplies a snapshot, never a live catalog client. */
class DailyDiscoveryRepository(
    private val filesDirProvider: () -> File,
    private val analysisStore: AnalysisStore = AnalysisStore(filesDirProvider),
    private val nowMsProvider: () -> Long = { System.currentTimeMillis() },
    private val todayKeyProvider: () -> String = { LocalDate.now().toString() },
    private val todayStartMsProvider: () -> Long = {
        LocalDate.now().atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli()
    },
) {
    data class TasteInputs(
        val listenerKey: String? = null,
        val profile: RecommendationEngine.ListenerProfile = RecommendationEngine.ListenerProfile(),
        val seedSongs: List<Song> = emptyList(),
        val catalog: List<Song> = emptyList(),
    )

    sealed interface LoadStatus {
        data object Ready : LoadStatus
        data object CachedOffline : LoadStatus
        data object OfflineNoCache : LoadStatus
        data class RateLimited(val waitSeconds: Long, val dailyLimitReached: Boolean) : LoadStatus
        data class Failed(val message: String) : LoadStatus
    }

    data class LoadResult(
        val collection: DailyDiscoveryCollection?,
        val state: DailyDiscoveryStateStore,
        val status: LoadStatus,
        val refreshAllowance: RefreshPolicyResult,
    )

    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
    }
    private val ioMutex = Mutex()
    private val stateFile by lazy { File(filesDirProvider(), STATE_FILE_NAME) }

    suspend fun loadState(): DailyDiscoveryStateStore = ioMutex.withLock {
        readStateUnlocked()
    }

    suspend fun loadOrRefresh(
        taste: TasteInputs,
        isNetworkAvailable: Boolean,
        forceRefresh: Boolean = false,
    ): LoadResult = withContext(Dispatchers.IO) {
        ioMutex.withLock {
            val todayKey = todayKeyProvider()
            val nowMs = nowMsProvider()
            val todayStartMs = todayStartMsProvider()

            val stored = readStateUnlocked()
            val initial = if (stored.cached != null && stored.cached.listenerKey != taste.listenerKey)
                DailyDiscoveryStateStore() else stored
            val sanitizedCached = initial.cached?.let { stripNotInterested(it, initial.feedbackByVideoId) }
            val available = taste.catalog.associateBy { it.videoId }
            val usable = sanitizedCached?.items.orEmpty().all {
                val current = available[it.song.videoId]
                if (current == null) isNetworkAvailable && it.song.localUri == null
                else it.song.localUri == current.localUri
            }

            val allowance = DailyDiscoveryPlanner.checkManualRefresh(
                nowMs = nowMs,
                todayStartMs = todayStartMs,
                refreshTimestampsMs = initial.refreshTimestampsMs,
            )

            val sameListener = sanitizedCached?.listenerKey == taste.listenerKey
            val freshToday = sanitizedCached != null &&
                sanitizedCached.items.isNotEmpty() &&
                sameListener &&
                !DailyDiscoveryPlanner.needsDailyRefresh(sanitizedCached, todayKey, taste.listenerKey)

            // Keep a stable mix across launches while its tracks are playable.
            if (!forceRefresh && freshToday && usable) {
                val resultCollection = if (isNetworkAvailable) {
                    sanitizedCached
                } else {
                    sanitizedCached?.copy(isStale = true, source = DiscoverySource.CACHED_OFFLINE)
                }
                return@withLock LoadResult(
                    collection = resultCollection,
                    state = initial.copy(cached = sanitizedCached),
                    status = if (isNetworkAvailable) LoadStatus.Ready else LoadStatus.CachedOffline,
                    refreshAllowance = allowance,
                )
            }

            // Manual refresh enforces sensible rate limits without wiping cached collection.
            if (forceRefresh) {
                when (allowance) {
                    is RefreshPolicyResult.Cooldown -> {
                        return@withLock LoadResult(
                            collection = sanitizedCached,
                            state = initial.copy(cached = sanitizedCached),
                            status = LoadStatus.RateLimited(allowance.waitSeconds, dailyLimitReached = false),
                            refreshAllowance = allowance,
                        )
                    }
                    RefreshPolicyResult.DailyLimitReached -> {
                        return@withLock LoadResult(
                            collection = sanitizedCached,
                            state = initial.copy(cached = sanitizedCached),
                            status = LoadStatus.RateLimited(0L, dailyLimitReached = true),
                            refreshAllowance = allowance,
                        )
                    }
                    is RefreshPolicyResult.Allowed -> Unit
                }
            }

            try {
                buildFreshCollection(
                    online = isNetworkAvailable,
                    prior = initial.copy(cached = sanitizedCached),
                    taste = taste,
                    todayKey = todayKey,
                    nowMs = nowMs,
                    todayStartMs = todayStartMs,
                    recordManualRefresh = forceRefresh,
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                DebugLog.w(TAG, "DailyDiscovery build error: ${e.message}")
                LoadResult(
                    collection = sanitizedCached?.copy(isStale = true),
                    state = initial.copy(cached = sanitizedCached),
                    status = LoadStatus.Failed(e.message ?: "Unable to refresh Daily Discovery"),
                    refreshAllowance = allowance,
                )
            }
        }
    }

    suspend fun recordFeedback(
        song: Song,
        action: DiscoveryFeedbackAction,
        genres: List<String> = emptyList(),
    ): DailyDiscoveryStateStore = ioMutex.withLock {
        val current = readStateUnlocked()
        val analysis = runCatching { analysisStore.load(song.videoId) }.getOrNull()
        val entry = DiscoveryFeedbackEntry(
            videoId = song.videoId,
            title = song.title,
            artist = song.artist,
            action = action,
            updatedAtMs = nowMsProvider(),
            genres = genres.take(4),
            bpm = analysis?.takeIf { it.isUsable }?.bpm,
            energy = analysis?.takeIf { it.isUsable && it.energyCurve.isNotEmpty() }
                ?.let { it.energyCurve.sumOf { sample -> sample.energy } / it.energyCurve.size },
        )
        val nextFeedback = (current.feedbackByVideoId + (song.videoId to entry))
            .entries
            .sortedByDescending { it.value.updatedAtMs }
            .take(MAX_FEEDBACK_HISTORY)
            .associate { it.key to it.value }

        val updatedCached = current.cached?.let { DailyDiscoveryPlanner.applyFeedbackToCollection(it, entry) }
        val nextState = current.copy(
            feedbackByVideoId = nextFeedback,
            cached = updatedCached,
        )
        writeStateUnlocked(nextState)
        nextState
    }

    suspend fun removeFeedback(videoId: String): DailyDiscoveryStateStore = ioMutex.withLock {
        val current = readStateUnlocked()
        current.copy(feedbackByVideoId = current.feedbackByVideoId - videoId).also(::writeStateUnlocked)
    }

    suspend fun clearAllData(): DailyDiscoveryStateStore = ioMutex.withLock {
        val empty = DailyDiscoveryStateStore()
        writeStateUnlocked(empty)
        empty
    }

    private fun buildFreshCollection(
        online: Boolean,
        prior: DailyDiscoveryStateStore,
        taste: TasteInputs,
        todayKey: String,
        nowMs: Long,
        todayStartMs: Long,
        recordManualRefresh: Boolean,
    ): LoadResult {
        val enrichedProfile = DailyDiscoveryPlanner.enrichProfileWithFeedback(
            base = taste.profile,
            feedback = prior.feedbackByVideoId,
        )
        val seedSongs = taste.seedSongs

        val likedOrTopIds = buildSet {
            addAll(enrichedProfile.likedTrackIds)
            seedSongs.take(15).forEach { if (it.videoId.isNotBlank()) add(it.videoId) }
        }
        val cachedAnalyses = run {
            likedOrTopIds.take(25).mapNotNull { id -> analysisStore.load(id)?.takeIf { it.isUsable } }
        }
        val audioSummary = DailyDiscoveryPlanner.buildAcousticSummary(cachedAnalyses, enrichedProfile.likedTrackIds)
        val effectiveProfile = enrichedProfile.copy(
            preferredBpm = audioSummary?.avgBpm ?: enrichedProfile.preferredBpm,
            preferredEnergy = audioSummary?.avgEnergy ?: enrichedProfile.preferredEnergy,
        )
        val isColdStart = DailyDiscoveryPlanner.isColdStart(effectiveProfile)
        val candidates = taste.catalog.distinctBy { it.videoId }.mapIndexed { index, song ->
            // Only read analyses already on disk. Never start analysis or resolve a stream.
            val analysis = if (index < 64) analysisStore.load(song.videoId)?.takeIf { it.isUsable } else null
            RecommendationEngine.TrackCandidate(
                song = song.copy(isCatalogueSong = true),
                sourceOrder = index,
                genres = effectiveProfile.artistGenres[normalizedArtistName(song.artist)].orEmpty(),
                bpm = analysis?.bpm,
                energy = analysis?.energyCurve?.takeIf { it.isNotEmpty() }?.map { it.energy }?.average(),
            )
        }
        val knownArtistKeys = buildSet {
            effectiveProfile.artists.forEach { addAll(RecommendationEngine.artistSet(it.name)) }
            seedSongs.forEach { addAll(RecommendationEngine.artistSet(it.artist)) }
        }
        val exclusionIds = (prior.cached?.items.orEmpty().map { it.song.videoId }
            .takeIf { recordManualRefresh }
            .orEmpty())
            .toSet()

        var curated = DailyDiscoveryPlanner.curateDailyMix(
            candidates = candidates,
            baseProfile = effectiveProfile,
            feedback = emptyMap(), // already applied above
            knownArtistKeys = knownArtistKeys,
            excludeVideoIds = exclusionIds,
            nowMs = nowMs,
            limit = DailyDiscoveryPlanner.MAX_DAILY_TRACKS,
            seed = nowMs xor todayKey.hashCode().toLong(),
        )
        // If manual refresh excluded everything from a tiny pool, retry without prior-mix exclusion
        if (curated.isEmpty() && exclusionIds.isNotEmpty()) {
            curated = DailyDiscoveryPlanner.curateDailyMix(
                candidates = candidates,
                baseProfile = effectiveProfile,
                feedback = emptyMap(),
                knownArtistKeys = knownArtistKeys,
                excludeVideoIds = emptySet(),
                nowMs = nowMs,
                limit = DailyDiscoveryPlanner.MAX_DAILY_TRACKS,
                seed = nowMs,
            )
        }

        val updatedRefreshes = if (recordManualRefresh && curated.isNotEmpty()) {
            DailyDiscoveryPlanner.pruneOldRefreshes(
                prior.refreshTimestampsMs + nowMs,
                todayStartMs - 86_400_000L,
            )
        } else {
            DailyDiscoveryPlanner.pruneOldRefreshes(prior.refreshTimestampsMs, todayStartMs - 86_400_000L)
        }
        val nextAllowance = DailyDiscoveryPlanner.checkManualRefresh(nowMs, todayStartMs, updatedRefreshes)

        if (curated.isEmpty()) {
            val fallbackCached = prior.cached?.copy(isStale = true)
            return LoadResult(
                collection = fallbackCached,
                state = prior.copy(refreshTimestampsMs = updatedRefreshes, cached = fallbackCached),
                status = when {
                    fallbackCached != null -> LoadStatus.CachedOffline
                    !online -> LoadStatus.OfflineNoCache
                    else -> LoadStatus.Failed("No eligible tracks on this device yet")
                },
                refreshAllowance = nextAllowance,
            )
        }

        val source = if (isColdStart) DiscoverySource.STARTER_COLD_START else DiscoverySource.LOCAL_TASTE
        val summaryText = buildLocalSummaryText(effectiveProfile, audioSummary)
        val collection = DailyDiscoveryCollection(
            dateKey = todayKey,
            generatedAtMs = nowMs,
            listenerKey = taste.listenerKey,
            items = curated,
            source = source,
            tasteSummary = summaryText,
            subgenres = effectiveProfile.favoriteGenres.keys.take(4),
            isStale = false,
        )
        val nextState = prior.copy(
            refreshTimestampsMs = updatedRefreshes,
            cached = collection,
        )
        writeStateUnlocked(nextState)
        return LoadResult(
            collection = collection,
            state = nextState,
            status = LoadStatus.Ready,
            refreshAllowance = nextAllowance,
        )
    }

    private fun buildLocalSummaryText(
        profile: RecommendationEngine.ListenerProfile,
        audio: DiscoveryAudioSummary?,
    ): String {
        val topArtists = profile.artists.take(2).map { it.name }.filter { it.isNotBlank() }
        val topGenre = profile.favoriteGenres.keys.firstOrNull()
        val parts = buildList {
            if (topArtists.isNotEmpty()) add("Inspired by ${topArtists.joinToString(" & ")}")
            if (!topGenre.isNullOrBlank()) add(topGenre)
            if (audio != null && audio.avgBpm > 0) add("~${audio.avgBpm.toInt()} BPM")
        }
        return if (parts.isEmpty()) {
            "Fresh daily tracks matched to your listening taste."
        } else {
            parts.joinToString(" · ")
        }
    }

    private fun stripNotInterested(
        collection: DailyDiscoveryCollection,
        feedback: Map<String, DiscoveryFeedbackEntry>,
    ): DailyDiscoveryCollection {
        val hidden = feedback.filterValues {
            it.action == DiscoveryFeedbackAction.NOT_INTERESTED ||
                it.action == DiscoveryFeedbackAction.LESS_LIKE_THIS
        }.keys
        if (hidden.isEmpty()) return collection
        return collection.copy(items = collection.items.filterNot { it.song.videoId in hidden })
    }

    private fun readStateUnlocked(): DailyDiscoveryStateStore {
        val file = stateFile
        if (!file.exists()) return DailyDiscoveryStateStore()
        return runCatching {
            json.decodeFromString(DailyDiscoveryStateStore.serializer(), file.readText()).let { stored ->
                // Discard pre-upgrade server selections even on the hydration-only path.
                if (stored.cached?.source == DiscoverySource.BACKEND_AI) stored.copy(cached = null) else stored
            }
        }.getOrElse {
            DebugLog.w(TAG, "Resetting unreadable DailyDiscovery state: ${it.message}")
            DailyDiscoveryStateStore()
        }
    }

    private fun writeStateUnlocked(state: DailyDiscoveryStateStore) {
        runCatching {
            val file = stateFile
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, "${file.name}.tmp")
            try {
                tmp.writeText(json.encodeToString(DailyDiscoveryStateStore.serializer(), state))
                try {
                    Files.move(tmp.toPath(), file.toPath(), StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
                } catch (_: AtomicMoveNotSupportedException) {
                    Files.move(tmp.toPath(), file.toPath(), StandardCopyOption.REPLACE_EXISTING)
                }
            } finally {
                tmp.delete()
            }
        }.onFailure { DebugLog.w(TAG, "Failed saving DailyDiscovery state: ${it.message}") }
    }

    private companion object {
        const val TAG = "DailyDiscoveryRepo"
        const val STATE_FILE_NAME = "daily_discovery_state.json"
        const val MAX_FEEDBACK_HISTORY = 250
    }
}
