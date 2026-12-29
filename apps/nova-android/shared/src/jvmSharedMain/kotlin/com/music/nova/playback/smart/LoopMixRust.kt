package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust

internal actual object LoopMixRust {
    private const val FEATURE = "loop_mix"

    private class DoubleBuf(initialCapacity: Int = 64) {
        private var data = DoubleArray(initialCapacity.coerceAtLeast(1))
        var size = 0
            private set

        fun add(value: Double) {
            if (size == data.size) {
                data = data.copyOf(data.size * 2)
            }
            data[size++] = value
        }

        fun toArray(): DoubleArray = data.copyOf(size)
    }

    private class FloatBuf(initialCapacity: Int = 64) {
        private var data = FloatArray(initialCapacity.coerceAtLeast(1))
        var size = 0
            private set

        fun addAll(values: FloatArray) {
            val need = size + values.size
            if (need > data.size) {
                var cap = data.size * 2
                while (cap < need) cap *= 2
                data = data.copyOf(cap)
            }
            values.copyInto(data, size)
            size = need
        }

        fun toArray(): FloatArray = data.copyOf(size)
    }

    actual fun sungSpans(lines: List<LoopMix.Line>): List<LoopMix.Span>? = NovaRust.runOrNull(FEATURE) {
        val n = lines.size
        val timeMs = LongArray(n)
        val endMs = LongArray(n)
        val hasEnd = BooleanArray(n)
        val blank = BooleanArray(n)
        for (i in 0 until n) {
            val line = lines[i]
            timeMs[i] = line.timeMs
            endMs[i] = line.endMs ?: 0L
            hasEnd[i] = line.endMs != null
            blank[i] = line.blank
        }
        val raw = nativeSungSpans(timeMs, endMs, hasEnd, blank) ?: return@runOrNull null
        if (raw.size < 2 || raw[0] != 1.0) return@runOrNull null
        val rawCount = raw[1]
        if (!rawCount.isFinite()) return@runOrNull null
        val count = rawCount.toInt()
        if (count < 0 || rawCount != count.toDouble() || count.toLong() * 3L != (raw.size - 2).toLong()) {
            return@runOrNull null
        }
        ArrayList<LoopMix.Span>(count).apply {
            for (i in 0 until count) {
                val base = 2 + i * 3
                add(LoopMix.Span(raw[base], raw[base + 1], raw[base + 2]))
            }
        }
    }

    actual fun maskStats(windows: List<CurveWindow>, from: Double, to: Double): DoubleArray? =
        NovaRust.runOrNull(FEATURE) {
            val winCount = windows.size
            val starts = DoubleArray(winCount)
            val rates = DoubleArray(winCount)
            val offsets = IntArray(winCount)
            val lengths = IntArray(winCount)
            val values = FloatBuf()
            for (i in 0 until winCount) {
                val w = windows[i]
                starts[i] = w.startTime
                rates[i] = w.frameRate
                offsets[i] = values.size
                lengths[i] = w.values.size
                values.addAll(w.values)
            }
            val raw = nativeMaskStats(starts, rates, offsets, lengths, values.toArray(), from, to)
                ?: return@runOrNull null
            if ((raw.size == 1 && raw[0] == 0.0) || (raw.size == 3 && raw[0] == 1.0)) raw else null
        }

    actual fun buildClock(plan: LoopMix.Plan): LoopMixClockData? = NovaRust.runOrNull(FEATURE) {
        val raw = nativeBuildClock(
            outBpm = plan.out.bpm,
            inBpm = plan.inn.bpm,
            fold = plan.fold,
            enterBars = plan.enterBars,
            rampBars = plan.rampBars,
            totalBars = plan.totalBars,
        ) ?: return@runOrNull null
        if (raw.size < 5 || raw[0] != 1.0) return@runOrNull null
        val rawBtLen = raw[4]
        if (!rawBtLen.isFinite()) return@runOrNull null
        val btLen = rawBtLen.toInt()
        if (btLen < 0 || rawBtLen != btLen.toDouble() || btLen.toLong() != (raw.size - 5).toLong()) {
            return@runOrNull null
        }
        LoopMixClockData(
            settleBeats = raw[1].toInt(),
            rampFrom = raw[2].toInt(),
            rampTo = raw[3].toInt(),
            beatTimes = raw.copyOfRange(5, raw.size),
        )
    }

    actual fun planWithClock(
        out: TrackAnalysis,
        outDuration: Double,
        inn: TrackAnalysis,
        inDuration: Double,
        earliestOutSec: Double,
        sungOut: List<LoopMix.Span>?,
        sungIn: List<LoopMix.Span>?,
        outVideo: Boolean,
        inVideo: Boolean,
    ): LoopMixPlanResult? = NovaRust.runOrNull(FEATURE) {
        val doubles = DoubleBuf(256)
        val floats = FloatBuf(256)
        doubles.add(earliestOutSec)
        doubles.add(if (outVideo) 1.0 else 0.0)
        doubles.add(if (inVideo) 1.0 else 0.0)
        encodeSide(doubles, floats, out, outDuration, out.tailBeats, sungOut)
        encodeSide(doubles, floats, inn, inDuration, inn.headBeats, sungIn)

        val raw = nativePlanWithClock(doubles.toArray(), floats.toArray()) ?: return@runOrNull null
        if (raw.size < 2) return@runOrNull null
        when (raw[0]) {
            0.0 -> {
                val rejection = decodeRejection(raw) ?: return@runOrNull null
                LoopMixPlanResult(plan = null, clock = null, rejection = rejection)
            }
            1.0 -> {
                if (raw.size < 24) return@runOrNull null
                val outCheck = decodeCheck(raw[7].toInt()) ?: return@runOrNull null
                val inCheck = decodeCheck(raw[14].toInt()) ?: return@runOrNull null
                val rawBtLen = raw[23]
                if (!rawBtLen.isFinite()) return@runOrNull null
                val btLen = rawBtLen.toInt()
                if (btLen < 0 || rawBtLen != btLen.toDouble() || btLen.toLong() != (raw.size - 24).toLong()) {
                    return@runOrNull null
                }
                val plan = LoopMix.Plan(
                    out = LoopMix.Pick(
                        loopStart = raw[1],
                        loopEnd = raw[2],
                        bars = raw[3].toInt(),
                        beatSec = raw[4],
                        bpm = raw[5],
                        vocal = raw[6],
                        checkedBy = outCheck,
                    ),
                    inn = LoopMix.Pick(
                        loopStart = raw[8],
                        loopEnd = raw[9],
                        bars = raw[10].toInt(),
                        beatSec = raw[11],
                        bpm = raw[12],
                        vocal = raw[13],
                        checkedBy = inCheck,
                    ),
                    fold = raw[15],
                    enterBars = raw[16].toInt(),
                    rampBars = raw[17].toInt(),
                    exitBars = raw[18].toInt(),
                    totalBars = raw[19].toInt(),
                )
                val clock = LoopMixClockData(
                    settleBeats = raw[20].toInt(),
                    rampFrom = raw[21].toInt(),
                    rampTo = raw[22].toInt(),
                    beatTimes = raw.copyOfRange(24, raw.size),
                )
                LoopMixPlanResult(plan = plan, clock = clock, rejection = null)
            }
            else -> null
        }
    }

    private fun encodeSide(
        doubles: DoubleBuf,
        floats: FloatBuf,
        analysis: TrackAnalysis,
        duration: Double,
        side: BeatSide?,
        sung: List<LoopMix.Span>?,
    ) {
        doubles.add(duration)
        doubles.add(analysis.bpm)
        doubles.add(analysis.beatInterval)
        doubles.add(analysis.firstBeat)
        doubles.add(analysis.contentEndTime)
        doubles.add(analysis.downbeats.size.toDouble())
        for (d in analysis.downbeats) doubles.add(d)
        if (side == null) {
            doubles.add(0.0)
        } else {
            doubles.add(1.0)
            doubles.add(side.bpm)
            doubles.add(side.downbeats.size.toDouble())
            for (d in side.downbeats) doubles.add(d)
        }
        encodeWindows(doubles, floats, analysis.levelWindows)
        doubles.add(analysis.energyCurve.size.toDouble())
        for (sample in analysis.energyCurve) {
            doubles.add(sample.time)
            doubles.add(sample.energy)
        }
        encodeWindows(doubles, floats, analysis.vocalWindows)
        if (sung == null) {
            doubles.add(0.0)
        } else {
            doubles.add(1.0)
            doubles.add(sung.size.toDouble())
            for (span in sung) {
                doubles.add(span.start)
                doubles.add(span.end)
                doubles.add(span.certainUntil)
            }
        }
    }

    private fun encodeWindows(doubles: DoubleBuf, floats: FloatBuf, windows: List<CurveWindow>) {
        doubles.add(windows.size.toDouble())
        for (window in windows) {
            doubles.add(window.startTime)
            doubles.add(window.frameRate)
            doubles.add(floats.size.toDouble())
            doubles.add(window.values.size.toDouble())
            floats.addAll(window.values)
        }
    }

    private fun decodeCheck(ord: Int): LoopMix.Check? = when (ord) {
        0 -> LoopMix.Check.LYRICS
        1 -> LoopMix.Check.MASK
        2 -> LoopMix.Check.LYRICS_AND_MASK
        else -> null
    }

    private fun decodeRejection(raw: DoubleArray): String? = when (raw[1].toInt()) {
        1 -> if (raw.size == 2) "a music video" else null
        2 -> if (raw.size == 2) "no grid on the outgoing song" else null
        3 -> if (raw.size == 2) "no grid on the incoming song" else null
        4 -> if (raw.size == 7) "outgoing: ${formatRejections(raw)}" else null
        5 -> if (raw.size == 7) "incoming: ${formatRejections(raw)}" else null
        6 -> if (raw.size == 2) "tempo ramp too steep" else null
        else -> null
    }

    private fun formatRejections(raw: DoubleArray): String {
        val loops = raw[2].toInt()
        if (loops == 0) return "no bar lines in the search"
        val quiet = raw[3].toInt()
        val lyrics = raw[4].toInt()
        val sung = raw[5].toInt()
        val unmasked = raw[6].toInt()
        return "$loops loops: $quiet quiet, $lyrics sung (lyrics), $sung sung (mask), $unmasked unmeasured"
    }

    private external fun nativeSungSpans(
        timeMs: LongArray,
        endMs: LongArray,
        hasEnd: BooleanArray,
        blank: BooleanArray,
    ): DoubleArray?

    private external fun nativeMaskStats(
        winStarts: DoubleArray,
        winRates: DoubleArray,
        winOffsets: IntArray,
        winLengths: IntArray,
        values: FloatArray,
        from: Double,
        to: Double,
    ): DoubleArray?

    private external fun nativeBuildClock(
        outBpm: Double,
        inBpm: Double,
        fold: Double,
        enterBars: Int,
        rampBars: Int,
        totalBars: Int,
    ): DoubleArray?

    private external fun nativePlanWithClock(
        doubles: DoubleArray,
        floats: FloatArray,
    ): DoubleArray?
}
