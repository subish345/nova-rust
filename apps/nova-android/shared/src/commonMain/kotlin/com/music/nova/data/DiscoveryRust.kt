package com.music.nova.data

import com.music.nova.playback.smart.TrackAnalysis

/** Null requests the Kotlin fallback. An empty native result is still a valid result. */
internal expect object DiscoveryRust {
    fun refresh(nowMs: Long, todayStartMs: Long, timestamps: List<Long>): RefreshPolicyResult?
    fun prune(timestamps: List<Long>, cutoffMs: Long): List<Long>?
    fun listeningPattern(hours: List<Long>): String?
    fun acoustics(analyses: List<TrackAnalysis>, likedOrTopIds: Set<String>): DoubleArray?
}
