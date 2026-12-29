package com.music.nova.data

/** Null requests the Kotlin fallback. An empty native result is still a valid result. */
internal expect object RankingRust {
    fun order(
        scored: List<RecommendationEngine.ScoredTrack>,
        mode: RecommendationEngine.RankingMode,
        personalized: Boolean,
        limit: Int,
    ): IntArray?
}
