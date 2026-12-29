package com.music.nova.playback

import com.music.nova.rust.NovaRust
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class EqualizerCurveRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("eq_curve"), "No native eq_curve call ran")
        }
    }

    @Test
    fun sectionGainPrecisionAndThresholdMatchKotlin() {
        val gains = floatArrayOf(-12f, -3.3333f, -0.0101f, -0.01f, -0.0099f, 0f, 0.0099f, 0.01f, 3.7f, 12f)
        val qs = floatArrayOf(0.5f, 0.707f, 1.0f, 2.2f)
        val freqs = floatArrayOf(20f, 60f, 250f, 1_000f, 4_000f, 14_000f, 20_000f)
        for (slot in EqLayout.slots) {
            for (g in gains) {
                for (q in qs) {
                    for (hz in freqs) {
                        val expected = sectionGainDbKotlin(slot, g, q, hz)
                        val actual = sectionGainDb(slot, g, q, hz)
                        assertEquals(expected, actual, 1e-6f, "slot=${slot.kind}/${slot.frequencyHz} g=$g q=$q hz=$hz")
                    }
                }
            }
        }
        checkNativeMode()
    }

    @Test
    fun allPresetsAndToneCurvesMatchKotlin() {
        for (preset in EqualizerPreset.entries) {
            if (preset == EqualizerPreset.CUSTOM) continue
            val curve = manualCurve(preset.bands)
            val expected = preampForKotlin(curve.gainsDb, curve.qs)
            assertEquals(expected, curve.preampDb, 1e-6f, "preset=$preset")
        }
        for (x in -EqLayout.TONE_STEPS..EqLayout.TONE_STEPS) {
            for (y in -EqLayout.TONE_STEPS..EqLayout.TONE_STEPS) {
                for (focused in listOf(false, true)) {
                    val curve = toneCurve(x, y, focused)
                    val expected = preampForKotlin(curve.gainsDb, curve.qs)
                    assertEquals(expected, curve.preampDb, 1e-6f, "tone=($x,$y,$focused)")
                }
            }
        }
        checkNativeMode()
    }
}
