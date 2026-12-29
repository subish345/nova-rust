package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust

internal actual object TransitionPlannerRust {
    private const val FEATURE = "transition_planner"

    private const val REASON_OUTGOING_TEMPO = 1 shl 0
    private const val REASON_INCOMING_TEMPO = 1 shl 1
    private const val REASON_BEAT_CONFIDENCE = 1 shl 2
    private const val REASON_TEMPO_DISTANCE = 1 shl 3
    private const val REASON_UNMIXABLE_PAIR = 1 shl 4

    // Exact KEY_INDEX from TransitionPlanner.kt using Unicode sharp (U+266F) and flat (U+266D).
    private val KEY_INDEX = mapOf(
        "C" to 0, "C♯" to 1, "D♭" to 1, "D" to 2, "D♯" to 3, "E♭" to 3,
        "E" to 4, "F" to 5, "F♯" to 6, "G♭" to 6, "G" to 7, "G♯" to 8,
        "A♭" to 8, "A" to 9, "A♯" to 10, "B♭" to 10, "B" to 11,
    )

    private class DoubleBuf(initialCapacity: Int = 256) {
        private var data = DoubleArray(initialCapacity.coerceAtLeast(1))
        var size = 0
            private set

        fun add(value: Double) {
            if (size == data.size) data = data.copyOf(data.size * 2)
            data[size++] = value
        }

        fun toArray(): DoubleArray = data.copyOf(size)
    }

    private fun mixInTypeCode(type: String): Double = when (type) {
        "main_drop" -> 1.0
        "intro_drop" -> 2.0
        "pickup" -> 3.0
        "phrase" -> 4.0
        else -> 0.0
    }

    private fun mixOutTypeCode(type: String): Double = when (type) {
        "energy_cliff" -> 1.0
        "interior_mix_out" -> 2.0
        "outro_start" -> 3.0
        "content_end" -> 4.0
        else -> 0.0
    }

    private fun decodeMixOutType(code: Int): String = when (code) {
        1 -> "energy_cliff"
        2 -> "interior_mix_out"
        3 -> "outro_start"
        else -> "content_end"
    }

    private fun encodeKey(
        analysis: TrackAnalysis,
        modeIds: HashMap<String, Int>,
    ): Pair<Int, Int> {
        if (analysis.key.isBlank() || analysis.keyConfidence < 0.25) return -1 to -1
        val parts = analysis.key.trim().split(' ')
        val idx = KEY_INDEX[parts.firstOrNull()] ?: -1
        val modeStr = parts.getOrNull(1)
        val modeId = if (modeStr == null) -1 else modeIds.getOrPut(modeStr) { modeIds.size }
        return idx to modeId
    }

    private fun encodeAnalysis(
        buf: DoubleBuf,
        a: TrackAnalysis,
        ready: Boolean,
        modeIds: HashMap<String, Int>,
    ) {
        val (keyIdx, keyMode) = encodeKey(a, modeIds)
        buf.add(a.bpm)
        buf.add(a.beatInterval)
        buf.add(a.beatConfidence)
        buf.add(a.duration)
        buf.add(a.contentEndTime)
        buf.add(a.mixInTime)
        buf.add(a.mixOutTime)
        buf.add(a.introEndTime)
        buf.add(a.outroStartTime)
        if (a.audibleStartTime == null) {
            buf.add(0.0)
        } else {
            buf.add(1.0)
            buf.add(a.audibleStartTime)
        }
        if (a.pickupTime == null) {
            buf.add(0.0)
        } else {
            buf.add(1.0)
            buf.add(a.pickupTime)
        }
        buf.add(a.firstBeat)
        buf.add(a.vocalProbability)
        buf.add(keyIdx.toDouble())
        buf.add(keyMode.toDouble())
        buf.add(if (ready) 1.0 else 0.0)

        buf.add(a.downbeats.size.toDouble())
        for (v in a.downbeats) buf.add(v)
        buf.add(a.phraseBoundaries.size.toDouble())
        for (v in a.phraseBoundaries) buf.add(v)

        buf.add(a.energyCurve.size.toDouble())
        for (s in a.energyCurve) buf.add(s.time)
        for (s in a.energyCurve) buf.add(s.energy)

        buf.add(a.lowEnergyCurve.size.toDouble())
        for (s in a.lowEnergyCurve) buf.add(s.time)
        for (s in a.lowEnergyCurve) buf.add(s.energy)

        buf.add(a.vocalActivityMask.size.toDouble())
        for (v in a.vocalActivityMask) buf.add(v)

        buf.add(a.mixInCandidates.size.toDouble())
        for (c in a.mixInCandidates) buf.add(c.time)
        for (c in a.mixInCandidates) buf.add(c.score)
        for (c in a.mixInCandidates) buf.add(mixInTypeCode(c.type))

        buf.add(a.mixOutCandidates.size.toDouble())
        for (c in a.mixOutCandidates) buf.add(c.time)
        for (c in a.mixOutCandidates) buf.add(c.score)
        for (c in a.mixOutCandidates) buf.add(mixOutTypeCode(c.type))
    }

    private fun decodeReason(code: Int): String? = when (code) {
        0 -> ""
        1 -> "no-duration"
        2 -> "standard"
        3 -> "before-standard-window"
        4 -> "short-duration-guard"
        5 -> "same-album-gapless"
        6 -> "before-gapless-window"
        7 -> "blocked-speech-or-live"
        8 -> "smart-short-crossfade"
        9 -> "before-short-crossfade-window"
        10 -> "smart-analysis-fallback"
        11 -> "before-smart-analysis-fallback-window"
        12 -> "smart-plain-crossfade"
        13 -> "before-plain-crossfade-window"
        14 -> "smart-unmixable-crossfade"
        15 -> "before-unmixable-crossfade"
        16 -> "smart-phrase-8-bar"
        17 -> "before-phrase-8-bar"
        18 -> "smart-phrase-16-bar"
        19 -> "before-phrase-16-bar"
        20 -> "smart-phrase-switch"
        21 -> "before-phrase-switch"
        22 -> "smart-duration"
        23 -> "before-smart-duration"
        else -> null
    }

    private fun decodeWsolaRefusal(code: Int): String? = when (code) {
        1 -> "outgoing-tempo"
        2 -> "incoming-tempo"
        3 -> "tempo-distance"
        4 -> "beat-confidence"
        5 -> "policy"
        6 -> "missing-duration"
        7 -> "incoming-mix-in"
        8 -> "overlap-too-long"
        9 -> "incoming-no-intro"
        10 -> "incoming-too-short"
        11 -> "incoming-no-runway"
        12 -> "outgoing-too-short"
        13 -> "outgoing-overlap-overruns"
        else -> null
    }

    private fun decodePolicyReasons(mask: Int): List<String> = buildList {
        if (mask and REASON_OUTGOING_TEMPO != 0) add("outgoing-tempo")
        if (mask and REASON_INCOMING_TEMPO != 0) add("incoming-tempo")
        if (mask and REASON_TEMPO_DISTANCE != 0) add("tempo-distance")
        if (mask and REASON_BEAT_CONFIDENCE != 0) add("beat-confidence")
        if (mask and REASON_UNMIXABLE_PAIR != 0) add("unmixable-pair")
    }

    actual fun isSpokenOrLive(track: TransitionTrackInfo?): Boolean? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeIsSpokenOrLive(
            hasTrack = track != null,
            title = track?.title?.toCharArray() ?: CharArray(0),
            artist = track?.artist?.toCharArray() ?: CharArray(0),
            album = track?.album?.toCharArray() ?: CharArray(0),
        ) ?: return@runOrNull null
        if (raw.size != 2 || raw[0] != 1) return@runOrNull null
        when (raw[1]) {
            0 -> false
            1 -> true
            else -> null
        }
    }

    actual fun planWsolaTransition(
        analysis: TrackAnalysis,
        nextAnalysis: TrackAnalysis,
        duration: Double,
        nextDuration: Double,
    ): WsolaPlanResult? = NovaRust.runOrNull(FEATURE) {
        val buf = DoubleBuf()
        val modes = HashMap<String, Int>()
        buf.add(duration)
        buf.add(nextDuration)
        encodeAnalysis(buf, analysis, ready = true, modes)
        encodeAnalysis(buf, nextAnalysis, ready = true, modes)

        val raw = nativePlanWsola(buf.toArray()) ?: return@runOrNull null
        if (raw.isEmpty()) return@runOrNull null
        when (raw[0]) {
            0.0 -> {
                if (raw.size != 2) return@runOrNull null
                val reason = decodeWsolaRefusal(raw[1].toInt()) ?: return@runOrNull null
                WsolaPlanResult.Refused(reason)
            }
            1.0 -> {
                if (raw.size != 21) return@runOrNull null
                val tier = when (raw[1].toInt()) {
                    0 -> TransitionTier.BEATMATCHED
                    1 -> TransitionTier.DJ_ASSISTED
                    2 -> TransitionTier.PLAIN_CROSSFADE
                    else -> return@runOrNull null
                }
                WsolaPlanResult.Planned(
                    tier = tier,
                    beatConfidence = raw[2],
                    mixOutType = decodeMixOutType(raw[3].toInt()),
                    vocalClash = raw[4] != 0.0,
                    transitionStart = raw[5],
                    transitionEnd = raw[6],
                    overlapSeconds = raw[7],
                    beats = raw[8].toInt(),
                    fadeBeats = raw[9].toInt(),
                    handoffFraction = raw[10],
                    bedPosition = raw[11],
                    bassSwapFraction = raw[12],
                    filterSweep = raw[13],
                    outgoingBpm = raw[14],
                    incomingBpm = raw[15],
                    stretchRatio = raw[16],
                    incomingCueTime = raw[17],
                    incomingDropTime = raw[18],
                    incomingHandoffTime = raw[19],
                    incomingResumeTime = raw[20],
                )
            }
            else -> null
        }
    }

    actual fun planTransition(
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
    ): TransitionPlan? = NovaRust.runOrNull(FEATURE) {
        val buf = DoubleBuf()
        val modes = HashMap<String, Int>()
        val curTrackDur = if (currentTrack == null || currentTrack.durationMs <= 0) 0.0 else currentTrack.durationMs / 1000.0
        val nxtTrackDur = if (nextTrack == null || nextTrack.durationMs <= 0) 0.0 else nextTrack.durationMs / 1000.0
        buf.add(curTrackDur)
        buf.add(nxtTrackDur)
        buf.add(currentTime)
        buf.add(duration)
        buf.add(fadeSeconds)
        buf.add(minFadeSeconds)
        buf.add(if (mode == CrossfadeMode.SMART) 1.0 else 0.0)
        buf.add(if (albumSequential) 1.0 else 0.0)
        buf.add(if (sameAlbum) 1.0 else 0.0)
        buf.add(if (spokenOrLive) 1.0 else 0.0)
        buf.add(if (advanced) 1.0 else 0.0)
        buf.add(phraseBars.toDouble())
        buf.add(if (mixWindow) 1.0 else 0.0)
        encodeAnalysis(buf, analysis, outReady, modes)
        encodeAnalysis(buf, nextAnalysis, inReady, modes)

        val raw = nativePlanTransition(buf.toArray()) ?: return@runOrNull null
        if (raw.size != 30 || raw[0] != 1.0) return@runOrNull null
        val reason = decodeReason(raw[4].toInt()) ?: return@runOrNull null
        val style = when (raw[8].toInt()) {
            0 -> TransitionStyle.EQUAL_POWER
            1 -> TransitionStyle.GAPLESS
            2 -> TransitionStyle.DJ_BLEND
            3 -> TransitionStyle.DJ_FILTER
            else -> return@runOrNull null
        }
        val variant = when (raw[22].toInt()) {
            0 -> FilterTransitionVariant.SWEEP
            1 -> FilterTransitionVariant.BASS_HANDOFF
            2 -> FilterTransitionVariant.ECHO_RIDE
            else -> return@runOrNull null
        }
        TransitionPlan(
            shouldStart = raw[1] != 0.0,
            markerVisible = raw[2] != 0.0,
            blocked = raw[3] != 0.0,
            reason = reason,
            transitionStart = raw[5],
            transitionEnd = raw[6],
            fadeSeconds = raw[7],
            transitionStyle = style,
            incomingCueTime = raw[9],
            incomingHandoffTime = raw[10],
            incomingPlaybackRate = raw[11],
            outgoingPlaybackRate = raw[12],
            handoffStartSeconds = raw[13],
            handoffDuration = raw[14],
            pickupSeconds = raw[15],
            transitionBeats = raw[16].toInt(),
            bassSwap = raw[17] != 0.0,
            handoffFraction = raw[18],
            bedPosition = raw[19],
            bassSwapFraction = raw[20],
            filterSweep = raw[21],
            filterVariant = variant,
            vocalOverlap = raw[23],
            outgoingBpm = raw[24],
            incomingBpm = raw[25],
            beatSeconds = raw[26],
            phaseLock = raw[27] != 0.0,
            echoSeconds = raw[28],
            policyReasons = decodePolicyReasons(raw[29].toInt()),
        )
    }

    private external fun nativeIsSpokenOrLive(
        hasTrack: Boolean,
        title: CharArray,
        artist: CharArray,
        album: CharArray,
    ): IntArray?

    private external fun nativePlanWsola(doubles: DoubleArray): DoubleArray?

    private external fun nativePlanTransition(doubles: DoubleArray): DoubleArray?
}
