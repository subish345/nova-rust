package com.music.nova.playback

import com.music.nova.rust.NovaRust

internal actual object EqualizerCurveRust {
    private const val FEATURE = "eq_curve"

    actual fun preampFor(gainsDb: FloatArray, qs: FloatArray): Float? =
        NovaRust.runOrNull(FEATURE) {
            val out = nativePreampFor(gainsDb, qs) ?: return@runOrNull null
            if (out.size == 1) out[0] else null
        }

    actual fun sectionGainDb(slot: FilterSlot, gainDb: Float, q: Float, hz: Float): Float? =
        NovaRust.runOrNull(FEATURE) {
            val out = nativeSectionGainDb(slot.kind.ordinal, slot.frequencyHz, gainDb, q, hz)
                ?: return@runOrNull null
            if (out.size == 1) out[0] else null
        }

    private external fun nativePreampFor(gainsDb: FloatArray, qs: FloatArray): FloatArray?

    private external fun nativeSectionGainDb(
        kind: Int,
        freqHz: Float,
        gainDb: Float,
        q: Float,
        hz: Float,
    ): FloatArray?
}
