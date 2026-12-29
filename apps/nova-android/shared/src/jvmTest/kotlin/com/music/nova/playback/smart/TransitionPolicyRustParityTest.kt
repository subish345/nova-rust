package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class TransitionPolicyRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("transition_policy"), "No native transition_policy call ran")
        }
    }

    @Test
    fun tierOctaveFoldEpsilonAndNonFiniteMatchKotlin() {
        val cases = listOf(
            listOf(120.0, 120.0, 0.8, 0.8),
            listOf(126.0, 63.0, 0.9, 0.7),
            listOf(80.0, 160.0, 0.55, 0.55),
            listOf(120.0, 120.0 / 0.9, 0.9, 0.9),
            listOf(120.0, 120.0 / 1.25, 0.9, 0.9),
            listOf(120.0, 120.0 / 0.8999, 0.9, 0.9),
            listOf(120.0, 120.0 / 1.2501, 0.9, 0.9),
            listOf(39.9, 220.1, 0.9, 0.9),
            listOf(120.0, 120.0, 0.05, 0.9),
            listOf(120.0, 120.0, 0.1, 0.19),
            listOf(90.0, 120.0, 0.4, 0.8),
            listOf(Double.NaN, 120.0, 0.9, 0.9),
            listOf(120.0, Double.POSITIVE_INFINITY, 0.9, Double.NaN),
            listOf(120.0, 120.0, Double.NEGATIVE_INFINITY, 0.9),
        )
        for ((outBpm, inBpm, outConf, inConf) in cases) {
            val a = TrackAnalysis(bpm = outBpm, beatConfidence = outConf)
            val b = TrackAnalysis(bpm = inBpm, beatConfidence = inConf)
            assertEquals(
                assessTransitionTierKotlin(a, b, false),
                assessTransitionTier(a, b, false),
                "case=($outBpm,$inBpm,$outConf,$inConf)",
            )
            assertEquals(
                assessTransitionTierKotlin(a, b, true),
                assessTransitionTier(a, b, true),
            )
        }
        checkNativeMode()
    }

    @Test
    fun simultaneousVocalAndAudibleSecondsEdgeCasesMatchKotlin() {
        val curve = listOf(
            EnergySample(0.0, 0.0),
            EnergySample(1.0, 0.5),
            EnergySample(2.0, 1.0),
            EnergySample(3.0, Double.NaN),
            EnergySample(4.0, 0.8),
            EnergySample(5.0, Double.POSITIVE_INFINITY),
            EnergySample(6.0, 0.05),
        )
        val out = TrackAnalysis(
            energyCurve = curve,
            vocalActivityMask = listOf(0.1, 0.3, 0.25, Double.NaN, 0.9, 0.4, 0.0),
        )
        val inn = TrackAnalysis(
            energyCurve = listOf(
                EnergySample(0.0, 0.5),
                EnergySample(1.5, 0.5),
                EnergySample(3.0, 0.5),
                EnergySample(4.5, 0.5),
            ),
            vocalActivityMask = listOf(0.24, 0.25, 0.8, 0.1),
        )
        for ((s, e, r) in listOf(
            Triple(0.0, 6.0, 1.0),
            Triple(1.0, 5.0, 1.2),
            Triple(0.5, 4.5, Double.NaN),
            Triple(3.0, 3.0, 1.0),
            Triple(4.0, 2.0, 1.0),
            Triple(Double.NaN, 4.0, 1.0),
        )) {
            assertEquals(
                simultaneousVocalFractionKotlin(out, inn, s, e, 0.0, r),
                simultaneousVocalFraction(out, inn, s, e, 0.0, r),
                "s=$s e=$e r=$r",
            )
            assertEquals(
                audibleSecondsBetweenKotlin(out, s, e),
                audibleSecondsBetween(out, s, e),
                "audible s=$s e=$e",
            )
        }
        assertEquals(audibleSecondsBetweenKotlin(TrackAnalysis(), 0.0, 1.0), audibleSecondsBetween(TrackAnalysis(), 0.0, 1.0))
        checkNativeMode()
    }

    @Test
    fun mixInAndMixOutRankingTieBreaksAndFallbacksMatchKotlin() {
        val curve = List(20) { EnergySample(it.toDouble(), if (it in 2..16) 1.0 else 0.01) }
        val analysis = TrackAnalysis(
            duration = 180.0,
            contentEndTime = 178.0,
            bpm = 120.0,
            beatInterval = 0.0,
            audibleStartTime = 2.0,
            downbeats = listOf(2.0, 4.0, 8.0, 12.0),
            energyCurve = curve,
            vocalActivityMask = List(20) { if (it in 5..8) 0.7 else 0.1 },
            mixInCandidates = listOf(
                MixCandidate(8.0, 0.5, "main_drop"),
                MixCandidate(4.0, 0.5, "intro_drop"),
                MixCandidate(12.0, 0.5, "pickup"),
                MixCandidate(6.0, 0.5, "phrase"),
                MixCandidate(10.0, 0.5, "custom_type"),
                MixCandidate(-1.0, 0.9, "main_drop"),
                MixCandidate(Double.NaN, 0.9, "main_drop"),
                MixCandidate(14.0, Double.NaN, "phrase"),
            ),
            mixOutCandidates = listOf(
                MixCandidate(170.0, 0.8, "energy_cliff"),
                MixCandidate(170.0, 0.8, "interior_mix_out"),
                MixCandidate(172.0, 0.85, "outro_start"),
                MixCandidate(150.0, 1.0, "energy_cliff"),
                MixCandidate(176.0, 0.5, "custom_out"),
                MixCandidate(Double.NaN, 1.0, "energy_cliff"),
            ),
        )
        assertEquals(rankMixInCandidatesKotlin(analysis), rankMixInCandidates(analysis))
        assertEquals(rankMixOutCandidatesKotlin(analysis, 0.0, 0.0), rankMixOutCandidates(analysis, 0.0, 0.0))
        assertEquals(rankMixOutCandidatesKotlin(analysis, 175.0, 180.0), rankMixOutCandidates(analysis, 175.0, 180.0))

        // Scalar fallback path when supplied mixOutCandidates is empty / filtered out.
        val fallbackAnalysis = TrackAnalysis(
            duration = 180.0,
            mixOutTime = 174.0,
            outroStartTime = 170.0,
            mixOutCandidates = listOf(MixCandidate(-2.0, 0.9, "energy_cliff")),
        )
        assertEquals(
            rankMixOutCandidatesKotlin(fallbackAnalysis, 0.0, 0.0),
            rankMixOutCandidates(fallbackAnalysis, 0.0, 0.0),
        )
        assertEquals(
            resolveMixOutAnchor(fallbackAnalysis),
            MixOutAnchor(174.0, "energy_cliff", 6.0),
        )
        checkNativeMode()
    }
}
