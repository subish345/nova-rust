package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust

internal actual object TransitionPolicyRust {
    private const val FEATURE = "transition_policy"

    private const val REASON_OUTGOING_TEMPO = 1 shl 0
    private const val REASON_INCOMING_TEMPO = 1 shl 1
    private const val REASON_BEAT_CONFIDENCE = 1 shl 2
    private const val REASON_TEMPO_DISTANCE = 1 shl 3

    private fun mixInTypeCode(type: String): Int = when (type) {
        "main_drop" -> 1
        "intro_drop" -> 2
        "pickup" -> 3
        "phrase" -> 4
        else -> 0
    }

    private fun mixOutTypeCode(type: String): Int = when (type) {
        "energy_cliff" -> 1
        "interior_mix_out" -> 2
        "outro_start" -> 3
        "content_end" -> 4
        else -> 0
    }

    private fun curveTimes(curve: List<EnergySample>): DoubleArray =
        DoubleArray(curve.size) { curve[it].time }

    private fun curveEnergies(curve: List<EnergySample>): DoubleArray =
        DoubleArray(curve.size) { curve[it].energy }

    actual fun simultaneousVocalFraction(
        outgoing: TrackAnalysis,
        incoming: TrackAnalysis,
        outStart: Double,
        outEnd: Double,
        inStart: Double,
        rate: Double,
    ): DoubleArray? = NovaRust.runOrNull(FEATURE) {
        val out = nativeSimultaneousVocalFraction(
            outMask = outgoing.vocalActivityMask.toDoubleArray(),
            outTimes = curveTimes(outgoing.energyCurve),
            inMask = incoming.vocalActivityMask.toDoubleArray(),
            inTimes = curveTimes(incoming.energyCurve),
            outStart = outStart,
            outEnd = outEnd,
            inStart = inStart,
            rate = rate,
        ) ?: return@runOrNull null
        if ((out.size == 1 && out[0] == 0.0) || (out.size == 2 && out[0] == 1.0)) out else null
    }

    actual fun audibleSecondsBetween(analysis: TrackAnalysis, start: Double, end: Double): DoubleArray? =
        NovaRust.runOrNull(FEATURE) {
            val out = nativeAudibleSecondsBetween(
                times = curveTimes(analysis.energyCurve),
                energies = curveEnergies(analysis.energyCurve),
                start = start,
                end = end,
            ) ?: return@runOrNull null
            if ((out.size == 1 && out[0] == 0.0) || (out.size == 2 && out[0] == 1.0)) out else null
        }

    actual fun rankMixInCandidates(analysis: TrackAnalysis): List<RankedMixCandidate>? =
        NovaRust.runOrNull(FEATURE) {
            val cands = analysis.mixInCandidates
            val times = DoubleArray(cands.size) { cands[it].time }
            val scores = DoubleArray(cands.size) { cands[it].score }
            val types = IntArray(cands.size) { mixInTypeCode(cands[it].type) }
            val out = nativeRankMixInCandidates(
                candTimes = times,
                candScores = scores,
                candTypes = types,
                beatInterval = analysis.beatInterval,
                bpm = analysis.bpm,
                audibleStart = audibleStartOf(analysis),
                downbeats = analysis.downbeats.toDoubleArray(),
                curveTimes = curveTimes(analysis.energyCurve),
                vocalMask = analysis.vocalActivityMask.toDoubleArray(),
            ) ?: return@runOrNull null
            if (out.size < 2 || out[0] != 1.0) return@runOrNull null
            val count = out[1].toInt()
            if (count < 0 || out.size != 2 + count * 2) return@runOrNull null
            buildList(count) {
                for (i in 0 until count) {
                    val idx = out[2 + i * 2].toInt()
                    if (idx !in cands.indices) return@runOrNull null
                    val candidate = cands[idx]
                    add(
                        RankedMixCandidate(
                            time = candidate.time,
                            score = candidate.score.orZero(),
                            type = candidate.type,
                            rankScore = out[2 + i * 2 + 1],
                        ),
                    )
                }
            }
        }

    actual fun rankMixOutCandidates(
        analysis: TrackAnalysis,
        contentEnd: Double,
        duration: Double,
    ): List<RankedMixCandidate>? = NovaRust.runOrNull(FEATURE) {
        val cands = analysis.mixOutCandidates
        val times = DoubleArray(cands.size) { cands[it].time }
        val scores = DoubleArray(cands.size) { cands[it].score }
        val types = IntArray(cands.size) { mixOutTypeCode(cands[it].type) }
        val out = nativeRankMixOutCandidates(
            candTimes = times,
            candScores = scores,
            candTypes = types,
            mixOutTime = analysis.mixOutTime,
            outroStartTime = analysis.outroStartTime,
            analysisContentEnd = analysis.contentEndTime,
            analysisDuration = analysis.duration,
            contentEndOverride = contentEnd,
            durationOverride = duration,
            curveTimes = curveTimes(analysis.energyCurve),
            curveEnergies = curveEnergies(analysis.energyCurve),
        ) ?: return@runOrNull null
        if (out.size < 2 || out[0] != 1.0) return@runOrNull null
        val count = out[1].toInt()
        if (count < 0 || out.size != 2 + count * 5) return@runOrNull null
        buildList(count) {
            for (i in 0 until count) {
                val base = 2 + i * 5
                val sourceId = out[base].toInt()
                val time = out[base + 1]
                val rankScore = out[base + 2]
                val discarded = out[base + 3]
                val measured = out[base + 4] != 0.0
                val (score, type) = when (sourceId) {
                    -1 -> 0.95 to "energy_cliff"
                    -2 -> 0.9 to "outro_start"
                    -3 -> 0.75 to "content_end"
                    else -> {
                        if (sourceId !in cands.indices) return@runOrNull null
                        val original = cands[sourceId]
                        original.score.orZero() to original.type
                    }
                }
                add(
                    RankedMixCandidate(
                        time = time,
                        score = score,
                        type = type,
                        rankScore = rankScore,
                        discardedMusicSeconds = discarded,
                        measured = measured,
                    ),
                )
            }
        }
    }

    actual fun assessTransitionTier(
        analysis: TrackAnalysis,
        nextAnalysis: TrackAnalysis,
        advanced: Boolean,
    ): TransitionPolicyVerdict? = NovaRust.runOrNull(FEATURE) {
        val out = nativeAssessTransitionTier(
            outgoingBpm = analysis.bpm,
            incomingBpm = nextAnalysis.bpm,
            outgoingConfidence = analysis.beatConfidence,
            incomingConfidence = nextAnalysis.beatConfidence,
            advanced = advanced,
        ) ?: return@runOrNull null
        if (out.size != 3) return@runOrNull null
        val tier = when (out[0].toInt()) {
            0 -> TransitionTier.BEATMATCHED
            1 -> TransitionTier.DJ_ASSISTED
            2 -> TransitionTier.PLAIN_CROSSFADE
            else -> return@runOrNull null
        }
        val mask = out[1].toInt()
        val reasons = buildList {
            if (mask and REASON_OUTGOING_TEMPO != 0) add("outgoing-tempo")
            if (mask and REASON_INCOMING_TEMPO != 0) add("incoming-tempo")
            if (mask and REASON_TEMPO_DISTANCE != 0) add("tempo-distance")
            if (mask and REASON_BEAT_CONFIDENCE != 0) add("beat-confidence")
        }
        TransitionPolicyVerdict(tier = tier, reasons = reasons, beatConfidence = out[2])
    }

    private external fun nativeSimultaneousVocalFraction(
        outMask: DoubleArray,
        outTimes: DoubleArray,
        inMask: DoubleArray,
        inTimes: DoubleArray,
        outStart: Double,
        outEnd: Double,
        inStart: Double,
        rate: Double,
    ): DoubleArray?

    private external fun nativeAudibleSecondsBetween(
        times: DoubleArray,
        energies: DoubleArray,
        start: Double,
        end: Double,
    ): DoubleArray?

    private external fun nativeRankMixInCandidates(
        candTimes: DoubleArray,
        candScores: DoubleArray,
        candTypes: IntArray,
        beatInterval: Double,
        bpm: Double,
        audibleStart: Double,
        downbeats: DoubleArray,
        curveTimes: DoubleArray,
        vocalMask: DoubleArray,
    ): DoubleArray?

    private external fun nativeRankMixOutCandidates(
        candTimes: DoubleArray,
        candScores: DoubleArray,
        candTypes: IntArray,
        mixOutTime: Double,
        outroStartTime: Double,
        analysisContentEnd: Double,
        analysisDuration: Double,
        contentEndOverride: Double,
        durationOverride: Double,
        curveTimes: DoubleArray,
        curveEnergies: DoubleArray,
    ): DoubleArray?

    private external fun nativeAssessTransitionTier(
        outgoingBpm: Double,
        incomingBpm: Double,
        outgoingConfidence: Double,
        incomingConfidence: Double,
        advanced: Boolean,
    ): DoubleArray?
}
