package com.music.nova.playback.smart

internal data class LoopMixClockData(
    val settleBeats: Int,
    val rampFrom: Int,
    val rampTo: Int,
    val beatTimes: DoubleArray,
)

internal data class LoopMixPlanResult(
    val plan: LoopMix.Plan?,
    val clock: LoopMixClockData?,
    val rejection: String?,
)

/** Null requests the Kotlin fallback. */
internal expect object LoopMixRust {
    fun sungSpans(lines: List<LoopMix.Line>): List<LoopMix.Span>?

    /** Returns `[0.0]` for null, `[1.0, share, longestRunSec]` when covered, or null on fallback. */
    fun maskStats(windows: List<CurveWindow>, from: Double, to: Double): DoubleArray?

    fun buildClock(plan: LoopMix.Plan): LoopMixClockData?

    fun planWithClock(
        out: TrackAnalysis,
        outDuration: Double,
        inn: TrackAnalysis,
        inDuration: Double,
        earliestOutSec: Double,
        sungOut: List<LoopMix.Span>?,
        sungIn: List<LoopMix.Span>?,
        outVideo: Boolean,
        inVideo: Boolean,
    ): LoopMixPlanResult?
}
