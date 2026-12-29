package com.music.nova.playback

/** Null requests the Kotlin fallback. */
internal expect object EqualizerCurveRust {
    fun preampFor(gainsDb: FloatArray, qs: FloatArray): Float?
    fun sectionGainDb(slot: FilterSlot, gainDb: Float, q: Float, hz: Float): Float?
}
