package com.music.nova.playback.smart

/** Null requests the Kotlin fallback. */
internal expect object TransitionPlannerRust {
    fun isSpokenOrLive(track: TransitionTrackInfo?): Boolean?

    fun planWsolaTransition(
        analysis: TrackAnalysis,
        nextAnalysis: TrackAnalysis,
        duration: Double,
        nextDuration: Double,
    ): WsolaPlanResult?

    fun planTransition(
        analysis: TrackAnalysis,
        nextAnalysis: TrackAnalysis,
        currentTrack: TransitionTrackInfo?,
        nextTrack: TransitionTrackInfo?,
        currentTime: Double,
        duration: Double,
        fadeSeconds: Double,
        minFadeSeconds: Double,
        mode: CrossfadeMode,
        albumSequential: Boolean,
        sameAlbum: Boolean,
        spokenOrLive: Boolean,
        advanced: Boolean,
        phraseBars: Int,
        mixWindow: Boolean,
        outReady: Boolean,
        inReady: Boolean,
    ): TransitionPlan?
}
