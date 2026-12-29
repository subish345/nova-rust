package com.music.nova.data

import com.music.nova.data.model.ArtistRef
import com.music.nova.data.model.PlaybackSourceType
import com.music.nova.data.model.Song
import com.music.nova.data.model.isThirdPartyUpload
import com.music.nova.playback.smart.TrackAnalysis
import kotlinx.serialization.Serializable
import kotlin.math.abs
import kotlin.math.min

/**
 * Pure multiplatform contracts, taste summarization, privacy sanitization,
 * diversity/novelty curation, rate limiting, and offline/feedback policies for
 * Android's **AI Daily Discovery**.
 *
 * Lives in `commonMain` so scoring, feedback, caching rules, and privacy filtering
 * remain deterministic, dependency-free, and unit-testable across targets.
 */
@Serializable
enum class DiscoveryFeedbackAction {
    LIKE,
    NOT_INTERESTED,
    MORE_LIKE_THIS,
    LESS_LIKE_THIS,
}

@Serializable
data class DiscoveryFeedbackEntry(
    val videoId: String,
    val title: String,
    val artist: String,
    val action: DiscoveryFeedbackAction,
    val updatedAtMs: Long,
    val genres: List<String> = emptyList(),
    val bpm: Double? = null,
    val energy: Double? = null,
)

@Serializable
data class StoredArtistRef(
    val name: String,
    val browseId: String? = null,
)

@Serializable
data class StoredDiscoverySong(
    val videoId: String,
    val title: String,
    val artist: String,
    val thumbnailUrl: String? = null,
    val durationText: String? = null,
    val artistId: String? = null,
    val artists: List<StoredArtistRef> = emptyList(),
    val albumId: String? = null,
    val albumName: String? = null,
    val isVideo: Boolean = false,
    val localUri: String? = null,
    val localPath: String? = null,
    val downloadFormat: String? = null,
) {
    fun toSong(sourceTitle: String = "Daily Discovery"): Song = Song(
        videoId = videoId,
        title = title,
        artist = artist,
        thumbnailUrl = thumbnailUrl,
        durationText = durationText,
        artistId = artistId,
        artists = artists.map { ArtistRef(name = it.name, browseId = it.browseId) },
        albumId = albumId,
        albumName = albumName,
        isVideo = isVideo,
        isVideoOrigin = isVideo,
        localUri = localUri,
        localPath = localPath,
        downloadFormat = downloadFormat,
        playbackSource = sourceTitle,
        playbackSourceType = PlaybackSourceType.HOME,
    )

    companion object {
        fun from(song: Song): StoredDiscoverySong = StoredDiscoverySong(
            videoId = song.videoId,
            title = song.title,
            artist = song.artist,
            thumbnailUrl = song.thumbnailUrl,
            durationText = song.durationText,
            artistId = song.artistId,
            artists = song.artists.map { StoredArtistRef(name = it.name, browseId = it.browseId) },
            albumId = song.albumId,
            albumName = song.albumName,
            isVideo = song.isVideo,
            localUri = song.localUri,
            localPath = song.localPath,
            downloadFormat = song.downloadFormat,
        )
    }
}

@Serializable
data class DailyDiscoveryTrack(
    val song: StoredDiscoverySong,
    val reason: String = "",
    val isUnfamiliarArtist: Boolean = false,
    val aiCurated: Boolean = false,
    val genres: List<String> = emptyList(),
    val bpm: Double? = null,
    val energy: Double? = null,
    val unavailable: Boolean = false,
) {
    fun toPlayableSong(): Song = song.toSong()
}

@Serializable
enum class DiscoverySource {
    BACKEND_AI,
    LOCAL_TASTE,
    CACHED_OFFLINE,
    STARTER_COLD_START,
}

@Serializable
data class DailyDiscoveryCollection(
    val dateKey: String,
    val generatedAtMs: Long,
    val listenerKey: String? = null,
    val items: List<DailyDiscoveryTrack>,
    val source: DiscoverySource,
    val tasteSummary: String = "",
    val subgenres: List<String> = emptyList(),
    val isStale: Boolean = false,
)

@Serializable
data class DailyDiscoveryStateStore(
    val feedbackByVideoId: Map<String, DiscoveryFeedbackEntry> = emptyMap(),
    val refreshTimestampsMs: List<Long> = emptyList(),
    val cached: DailyDiscoveryCollection? = null,
)

@Serializable
data class DiscoveryAudioSummary(
    val avgBpm: Double = 0.0,
    val avgEnergy: Double = 0.5,
    val topKeys: List<String> = emptyList(),
)

sealed interface RefreshPolicyResult {
    data class Allowed(val remainingToday: Int) : RefreshPolicyResult
    data class Cooldown(val waitSeconds: Long) : RefreshPolicyResult
    data object DailyLimitReached : RefreshPolicyResult
}

object DailyDiscoveryPlanner {

    const val MAX_MANUAL_REFRESHES_PER_DAY = 3
    const val MANUAL_REFRESH_COOLDOWN_MS = 60_000L
    const val MAX_DAILY_TRACKS = 24
    const val MIN_HISTORY_FOR_PERSONALIZATION = 2

    fun checkManualRefresh(
        nowMs: Long,
        todayStartMs: Long,
        refreshTimestampsMs: List<Long>,
    ): RefreshPolicyResult = DiscoveryRust.refresh(nowMs, todayStartMs, refreshTimestampsMs)
        ?: checkManualRefreshKotlin(nowMs, todayStartMs, refreshTimestampsMs)

    internal fun checkManualRefreshKotlin(
        nowMs: Long,
        todayStartMs: Long,
        refreshTimestampsMs: List<Long>,
    ): RefreshPolicyResult {
        val todays = refreshTimestampsMs.filter { it >= todayStartMs }.sorted()
        if (todays.size >= MAX_MANUAL_REFRESHES_PER_DAY) {
            return RefreshPolicyResult.DailyLimitReached
        }
        val latest = todays.lastOrNull()
        if (latest != null && nowMs - latest < MANUAL_REFRESH_COOLDOWN_MS) {
            val remainingMs = (MANUAL_REFRESH_COOLDOWN_MS - (nowMs - latest)).coerceAtLeast(1_000L)
            val waitSeconds = (remainingMs + 999L) / 1_000L
            return RefreshPolicyResult.Cooldown(waitSeconds)
        }
        return RefreshPolicyResult.Allowed(remainingToday = MAX_MANUAL_REFRESHES_PER_DAY - todays.size)
    }

    fun pruneOldRefreshes(refreshTimestampsMs: List<Long>, cutoffMs: Long): List<Long> =
        DiscoveryRust.prune(refreshTimestampsMs, cutoffMs)
            ?: pruneOldRefreshesKotlin(refreshTimestampsMs, cutoffMs)

    internal fun pruneOldRefreshesKotlin(refreshTimestampsMs: List<Long>, cutoffMs: Long): List<Long> =
        refreshTimestampsMs.filter { it >= cutoffMs }.takeLast(12)

    fun needsDailyRefresh(
        cached: DailyDiscoveryCollection?,
        todayKey: String,
        listenerKey: String?,
    ): Boolean {
        if (cached == null || cached.items.isEmpty()) return true
        if (cached.listenerKey != listenerKey) return true
        if (cached.dateKey != todayKey) return true
        return false
    }

    /** Distills raw 24-hour play counts into one anonymous pattern label without sending timestamps. */
    fun deriveListeningPattern(hourOfDay: List<Long>): String =
        DiscoveryRust.listeningPattern(hourOfDay) ?: deriveListeningPatternKotlin(hourOfDay)

    internal fun deriveListeningPatternKotlin(hourOfDay: List<Long>): String {
        if (hourOfDay.size < 24) return ""
        val total = hourOfDay.sum()
        if (total <= 0L) return ""
        var morning = 0L
        var afternoon = 0L
        var evening = 0L
        var night = 0L
        for (h in 0 until 24) {
            val v = hourOfDay[h]
            when (h) {
                in 5..11 -> morning += v
                in 12..16 -> afternoon += v
                in 17..21 -> evening += v
                else -> night += v
            }
        }
        val buckets = listOf(
            "Morning listener" to morning,
            "Daytime listener" to afternoon,
            "Evening listener" to evening,
            "Late-night listener" to night,
        ).sortedByDescending { it.second }
        val top = buckets.first()
        return if (top.second.toDouble() / total >= 0.34) top.first else "All-day eclectic listener"
    }

    /** Summarizes pre-analyzed cached tracks into an aggregate BPM/energy sweet spot. */
    fun buildAcousticSummary(
        analyses: List<TrackAnalysis>,
        likedOrTopIds: Set<String>,
    ): DiscoveryAudioSummary? {
        // A successful empty native result means there was no usable tempo.
        val summary = DiscoveryRust.acoustics(analyses, likedOrTopIds)
            ?: return buildAcousticSummaryKotlin(analyses, likedOrTopIds)
        return if (summary.isEmpty()) null else DiscoveryAudioSummary(summary[0], summary[1])
    }

    internal fun buildAcousticSummaryKotlin(
        analyses: List<TrackAnalysis>,
        likedOrTopIds: Set<String>,
    ): DiscoveryAudioSummary? {
        var bpmSum = 0.0
        var bpmWeight = 0.0
        var energySum = 0.0
        var energyWeight = 0.0
        for (analysis in analyses) {
            if (!analysis.isUsable) continue
            val weight = if (analysis.trackId in likedOrTopIds) 2.5 else 1.0
            if (analysis.bpm in 40.0..240.0) {
                bpmSum += analysis.bpm * weight
                bpmWeight += weight
            }
            val meanE = analysis.energyCurve.takeIf { it.isNotEmpty() }
                ?.let { curve -> curve.sumOf { it.energy } / curve.size }
            if (meanE != null && meanE > 0.0 && meanE.isFinite()) {
                val clamped = meanE.coerceIn(0.0, 1.0)
                energySum += clamped * weight
                energyWeight += weight
            }
        }
        if (bpmWeight <= 0.0) return null
        val avgBpm = ((bpmSum / bpmWeight) * 10.0).toInt() / 10.0
        val avgEnergy = if (energyWeight > 0.0) ((energySum / energyWeight) * 100.0).toInt() / 100.0 else 0.5
        return DiscoveryAudioSummary(
            avgBpm = avgBpm,
            avgEnergy = avgEnergy,
            topKeys = emptyList(),
        )
    }

    /**
     * Merges stored Daily Discovery feedback actions with listener profile so
     * [RecommendationEngine.rankTracks] can learn locally.
     */
    fun enrichProfileWithFeedback(
        base: RecommendationEngine.ListenerProfile,
        feedback: Map<String, DiscoveryFeedbackEntry>,
    ): RecommendationEngine.ListenerProfile {
        if (feedback.isEmpty()) return base
        val likedIds = base.likedTrackIds.toMutableSet()
        val hiddenIds = base.hiddenTrackIds.toMutableSet()
        val moreArtists = base.moreLikeArtists.toMutableSet()
        val lessArtists = base.lessLikeArtists.toMutableSet()
        val favoriteGenres = base.favoriteGenres.toMutableMap()
        val dislikedGenres = base.dislikedGenres.toMutableSet()

        for ((id, entry) in feedback) {
            val credits = RecommendationEngine.artistSet(entry.artist)
            when (entry.action) {
                DiscoveryFeedbackAction.LIKE -> {
                    likedIds += id
                    entry.genres.forEach { g ->
                        val k = g.lowercase().trim()
                        if (k.isNotEmpty()) favoriteGenres[k] = (favoriteGenres[k] ?: 0.0) + 0.35
                    }
                }
                DiscoveryFeedbackAction.MORE_LIKE_THIS -> {
                    likedIds += id
                    moreArtists += credits
                    entry.genres.forEach { g ->
                        val k = g.lowercase().trim()
                        if (k.isNotEmpty()) favoriteGenres[k] = (favoriteGenres[k] ?: 0.0) + 0.55
                    }
                }
                DiscoveryFeedbackAction.NOT_INTERESTED -> {
                    hiddenIds += id
                    lessArtists += credits
                }
                DiscoveryFeedbackAction.LESS_LIKE_THIS -> {
                    hiddenIds += id
                    lessArtists += credits
                    entry.genres.forEach { g ->
                        val k = g.lowercase().trim()
                        if (k.isNotEmpty() && k !in favoriteGenres) dislikedGenres += k
                    }
                }
            }
        }
        return base.copy(
            likedTrackIds = likedIds,
            hiddenTrackIds = hiddenIds,
            moreLikeArtists = moreArtists,
            lessLikeArtists = lessArtists,
            favoriteGenres = favoriteGenres,
            dislikedGenres = dislikedGenres,
        )
    }

    /**
     * Produces a personalized, artist/genre-diverse Daily Discovery lineup by reusing
     * [RecommendationEngine.rankTracks] plus discovery reason tags and unfamiliar-artist tagging.
     */
    fun curateDailyMix(
        candidates: List<RecommendationEngine.TrackCandidate>,
        baseProfile: RecommendationEngine.ListenerProfile,
        feedback: Map<String, DiscoveryFeedbackEntry>,
        knownArtistKeys: Set<String>,
        excludeVideoIds: Set<String> = emptySet(),
        nowMs: Long = 0L,
        limit: Int = MAX_DAILY_TRACKS,
        seed: Long = 0L,
    ): List<DailyDiscoveryTrack> {
        if (candidates.isEmpty()) return emptyList()
        val enrichedProfile = enrichProfileWithFeedback(baseProfile, feedback)
            .let { prof ->
                if (excludeVideoIds.isEmpty()) prof
                else prof.copy(hiddenTrackIds = prof.hiddenTrackIds + excludeVideoIds)
            }

        val cleanCandidates = candidates.filter { cand ->
            val song = cand.song
            song.videoId.isNotBlank() &&
                song.title.isNotBlank() &&
                !song.isThirdPartyUpload() &&
                song.videoId !in enrichedProfile.hiddenTrackIds &&
                song.videoId !in enrichedProfile.dislikedTrackIds
        }
        if (cleanCandidates.isEmpty()) return emptyList()

        // First try strict DISCOVERY mode (excludes known songs & skips, balances ~70% unfamiliar artists)
        var ranked = RecommendationEngine.rankTracks(
            candidates = cleanCandidates,
            profile = enrichedProfile,
            mode = RecommendationEngine.RankingMode.DISCOVERY,
            nowMs = nowMs,
            limit = limit,
            seed = seed,
        )

        // If the listener is brand new or candidate pool is small and strict discovery returned < 8,
        // widen cleanly with SUPERMIX rules (still excluding Not Interested / repeatedly skipped / recent)
        if (ranked.size < min(8, limit)) {
            val extra = RecommendationEngine.rankTracks(
                candidates = cleanCandidates,
                profile = enrichedProfile,
                mode = RecommendationEngine.RankingMode.SUPERMIX,
                nowMs = nowMs,
                limit = limit,
                seed = seed + 17L,
            )
            val seen = ranked.mapTo(HashSet()) { RecommendationEngine.recordingKey(it.title, it.artist) }
            val merged = ranked.toMutableList()
            for (song in extra) {
                if (merged.size >= limit) break
                val key = RecommendationEngine.recordingKey(song.title, song.artist)
                if (seen.add(key)) merged += song
            }
            ranked = merged
        }

        val candidateByVideoId = LinkedHashMap<String, RecommendationEngine.TrackCandidate>(cleanCandidates.size)
        for (cand in cleanCandidates) {
            val prev = candidateByVideoId[cand.song.videoId]
            if (prev == null || (!prev.aiCurated && cand.aiCurated)) {
                candidateByVideoId[cand.song.videoId] = cand
            }
        }

        return ranked.map { song ->
            val cand = candidateByVideoId[song.videoId]
            val credits = RecommendationEngine.artistSet(song.artist)
            val isUnfamiliar = credits.isNotEmpty() && credits.none { it in knownArtistKeys }
            val reason = formatReason(
                song = song,
                candidate = cand,
                profile = enrichedProfile,
                isUnfamiliar = isUnfamiliar,
            )
            DailyDiscoveryTrack(
                song = StoredDiscoverySong.from(song),
                reason = reason,
                isUnfamiliarArtist = isUnfamiliar,
                aiCurated = cand?.aiCurated == true,
                genres = cand?.genres.orEmpty(),
                bpm = cand?.bpm,
                energy = cand?.energy,
            )
        }
    }

    private fun formatReason(
        song: Song,
        candidate: RecommendationEngine.TrackCandidate?,
        profile: RecommendationEngine.ListenerProfile,
        isUnfamiliar: Boolean,
    ): String {
        candidate?.reasonTag?.trim()?.takeIf { it.isNotBlank() }?.let { tag ->
            return tag
        }
        val credits = RecommendationEngine.artistSet(song.artist)
        val matchedGenre = candidate?.genres?.firstOrNull { it.lowercase() in profile.favoriteGenres }
            ?: candidate?.genres?.firstOrNull()
        val matchedMoreLike = credits.any { it in profile.moreLikeArtists }
        val bpm = candidate?.bpm
        val targetBpm = profile.preferredBpm
        val bpmMatch = bpm != null && targetBpm != null && abs(bpm - targetBpm) <= 12.0

        return when {
            matchedMoreLike -> "More like artists you rated up"
            isUnfamiliar && candidate?.aiCurated == true -> "New artist · AI taste match"
            isUnfamiliar && matchedGenre != null -> "New artist · $matchedGenre"
            bpmMatch -> "Matches your ~${bpm.toInt()} BPM groove"
            isUnfamiliar -> "New artist aligned with your taste"
            candidate?.isNewRelease == true -> "Fresh release for you"
            matchedGenre != null -> "Picked for your $matchedGenre mix"
            else -> "Matched from your listening profile"
        }
    }

    /** Updates an existing cached collection immediately after the user gives feedback on a track. */
    fun applyFeedbackToCollection(
        collection: DailyDiscoveryCollection,
        entry: DiscoveryFeedbackEntry,
    ): DailyDiscoveryCollection {
        val dislikedCredits = RecommendationEngine.artistSet(entry.artist)
        val updated = when (entry.action) {
            DiscoveryFeedbackAction.NOT_INTERESTED -> {
                collection.items.filterNot { it.song.videoId == entry.videoId }
            }
            DiscoveryFeedbackAction.LESS_LIKE_THIS -> {
                val kept = collection.items.filterNot { it.song.videoId == entry.videoId }
                val other = kept.filter { item ->
                    RecommendationEngine.artistSet(item.song.artist).none { it in dislikedCredits }
                }
                val sameArtistTail = kept.filter { item ->
                    RecommendationEngine.artistSet(item.song.artist).any { it in dislikedCredits }
                }
                other + sameArtistTail
            }
            DiscoveryFeedbackAction.LIKE, DiscoveryFeedbackAction.MORE_LIKE_THIS -> {
                collection.items
            }
        }
        return collection.copy(items = updated)
    }

    /** Estimates whether a listener is a cold-start / minimal-history user. */
    fun isColdStart(profile: RecommendationEngine.ListenerProfile): Boolean {
        val significantTracks = profile.tracks.values.count { it.plays > 0 || it.liked } + profile.likedTrackIds.size
        return significantTracks < MIN_HISTORY_FOR_PERSONALIZATION && profile.artists.size < 2
    }
}
