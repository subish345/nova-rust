package com.music.nova.playback.smart

/** Null requests the Kotlin fallback. */
internal expect object TransitionPolicyRust {
    /** Returns `[0.0]` for null, `[1.0, value]` for a computed fraction, or null on fallback. */
    fun simultaneousVocalFraction(
        outgoing: TrackAnalysis,
        incoming: TrackAnalysis,
        outStart: Double,
        outEnd: Double,
        inStart: Double,
        rate: Double,
    ): DoubleArray?

    /** Returns `[0.0]` for null, `[1.0, value]` for computed seconds, or null on fallback. */
    fun audibleSecondsBetween(analysis: TrackAnalysis, start: Double, end: Double): DoubleArray?

    fun rankMixInCandidates(analysis: TrackAnalysis): List<RankedMixCandidate>?

    fun rankMixOutCandidates(
        analysis: TrackAnalysis,
        contentEnd: Double,
        duration: Double,
    ): List<RankedMixCandidate>?

    fun assessTransitionTier(
        analysis: TrackAnalysis,
        nextAnalysis: TrackAnalysis,
        advanced: Boolean,
    ): TransitionPolicyVerdict?
}
