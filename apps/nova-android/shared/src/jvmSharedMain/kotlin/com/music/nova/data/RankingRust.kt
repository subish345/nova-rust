package com.music.nova.data

import com.music.nova.rust.NovaRust

internal actual object RankingRust {
    actual fun order(
        scored: List<RecommendationEngine.ScoredTrack>,
        mode: RecommendationEngine.RankingMode,
        personalized: Boolean,
        limit: Int,
    ): IntArray? = NovaRust.runOrNull("ranking") {
        if (scored.size > Int.MAX_VALUE / 4) return@runOrNull null
        val records = LongArray(scored.size * 4)
        val artists = HashMap<String, Long>()
        val genres = HashMap<String, Long>()
        var offset = 0
        for (item in scored) {
            // Double.toBits canonicalizes NaN and preserves +0.0 vs -0.0.
            records[offset++] = item.score.toBits()
            records[offset++] = if (item.primaryArtistKey.isEmpty()) {
                0L
            } else {
                artists.getOrPut(item.primaryArtistKey) { (artists.size + 1).toLong() }
            }
            records[offset++] = if (item.primaryGenreKey.isEmpty()) {
                0L
            } else {
                genres.getOrPut(item.primaryGenreKey) { (genres.size + 1).toLong() }
            }
            var flags = 0L
            if (item.isFamiliar) flags = flags or 1L
            if (item.isDiscovery) flags = flags or 2L
            if (item.isUnfamiliarArtist) flags = flags or 4L
            records[offset++] = flags
        }
        val modeCode = when (mode) {
            RecommendationEngine.RankingMode.TOP_PICK,
            RecommendationEngine.RankingMode.NEW_RELEASE -> 0
            RecommendationEngine.RankingMode.MOOD,
            RecommendationEngine.RankingMode.SUPERMIX -> 1
            RecommendationEngine.RankingMode.DISCOVERY -> 2
            RecommendationEngine.RankingMode.ARTIST_STATION -> 3
        }
        val out = nativeOrder(records, modeCode, personalized, limit) ?: return@runOrNull null
        if (limit < 0 || out.size > minOf(limit, scored.size)) return@runOrNull null
        val seen = BooleanArray(scored.size)
        for (index in out) {
            if (index !in scored.indices || seen[index]) return@runOrNull null
            seen[index] = true
        }
        out
    }

    private external fun nativeOrder(
        records: LongArray,
        mode: Int,
        personalized: Boolean,
        limit: Int,
    ): IntArray?
}
