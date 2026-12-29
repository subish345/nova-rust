package com.music.nova.data

import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.rust.NovaRust

internal actual object DiscoveryRust {
    actual fun refresh(nowMs: Long, todayStartMs: Long, timestamps: List<Long>): RefreshPolicyResult? =
        NovaRust.runOrNull("discovery") {
            val pair = nativeRefresh(
                nowMs,
                todayStartMs,
                timestamps.toLongArray(),
                DailyDiscoveryPlanner.MAX_MANUAL_REFRESHES_PER_DAY,
                DailyDiscoveryPlanner.MANUAL_REFRESH_COOLDOWN_MS,
            )?.takeIf { it.size == 2 } ?: return@runOrNull null
            when (pair[0]) {
                0L -> RefreshPolicyResult.Allowed(pair[1].toInt())
                1L -> RefreshPolicyResult.Cooldown(pair[1])
                2L -> RefreshPolicyResult.DailyLimitReached
                else -> null
            }
        }

    actual fun prune(timestamps: List<Long>, cutoffMs: Long): List<Long>? =
        NovaRust.runOrNull("discovery") { nativePrune(timestamps.toLongArray(), cutoffMs)?.toList() }

    actual fun listeningPattern(hours: List<Long>): String? =
        NovaRust.runOrNull("discovery") {
            when (nativeListeningPattern(hours.toLongArray())) {
                0 -> ""
                1 -> "Morning listener"
                2 -> "Daytime listener"
                3 -> "Evening listener"
                4 -> "Late-night listener"
                5 -> "All-day eclectic listener"
                else -> null
            }
        }

    actual fun acoustics(analyses: List<TrackAnalysis>, likedOrTopIds: Set<String>): DoubleArray? =
        NovaRust.runOrNull("discovery") {
            // Each record is BPM, mean energy and a liked flag. Keep track IDs and
            // individual samples out of the JNI call. Rust applies both weights.
            val records = DoubleArray(analyses.count { it.isUsable } * 3)
            var i = 0
            for (analysis in analyses) {
                if (!analysis.isUsable) continue
                records[i++] = analysis.bpm
                val curve = analysis.energyCurve
                records[i++] = if (curve.isEmpty()) 0.0 else curve.sumOf { it.energy } / curve.size
                records[i++] = if (analysis.trackId in likedOrTopIds) 1.0 else 0.0
            }
            nativeAcoustics(records)?.takeIf { it.isEmpty() || it.size == 2 }
        }

    private external fun nativeRefresh(
        nowMs: Long,
        todayStartMs: Long,
        timestamps: LongArray,
        limit: Int,
        cooldownMs: Long,
    ): LongArray?
    private external fun nativePrune(timestamps: LongArray, cutoffMs: Long): LongArray?
    private external fun nativeListeningPattern(hours: LongArray): Int
    private external fun nativeAcoustics(records: DoubleArray): DoubleArray?
}
