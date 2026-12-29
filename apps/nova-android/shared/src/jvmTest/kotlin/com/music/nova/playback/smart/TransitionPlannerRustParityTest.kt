package com.music.nova.playback.smart

import com.music.nova.rust.NovaRust
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class TransitionPlannerRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("transition_planner"), "No native transition_planner call ran")
        }
    }

    private fun curve(duration: Double, step: Double = 0.5, fn: (Double) -> Double): List<EnergySample> {
        val count = (duration / step).toInt() + 1
        return List(count) { i -> EnergySample(i * step, fn(i * step)) }
    }

    private fun readyTrack(
        id: String,
        bpm: Double,
        key: String,
        duration: Double = 180.0,
        beatConf: Double = 0.9,
        keyConf: Double = 0.9,
        mixIn: Double = 16.0,
        mixOut: Double = 168.0,
        vocalProb: Double = 0.3,
        vocalFn: (Double) -> Double = { 0.05 },
        energyFn: (Double) -> Double = { 0.7 },
        lowFn: (Double) -> Double = { 0.6 },
        mixOutCandidates: List<MixCandidate> = emptyList(),
        mixInCandidates: List<MixCandidate> = emptyList(),
    ): TrackAnalysis {
        val beat = 60.0 / bpm
        val downs = generateSequence(0.0) { it + beat * 4.0 }.takeWhile { it <= duration }.toList()
        val phrases = generateSequence(0.0) { it + beat * 16.0 }.takeWhile { it <= duration }.toList()
        val ec = curve(duration, 0.5, energyFn)
        val lc = curve(duration, 0.5, lowFn)
        return TrackAnalysis(
            trackId = id,
            status = TrackAnalysis.STATUS_READY,
            duration = duration,
            contentEndTime = duration,
            bpm = bpm,
            beatInterval = beat,
            beatConfidence = beatConf,
            key = key,
            keyConfidence = keyConf,
            mixInTime = mixIn,
            mixOutTime = mixOut,
            introEndTime = mixIn,
            outroStartTime = mixOut,
            audibleStartTime = 0.0,
            pickupTime = 0.0,
            firstBeat = 0.0,
            vocalProbability = vocalProb,
            downbeats = downs,
            phraseBoundaries = phrases,
            energyCurve = ec,
            lowEnergyCurve = lc,
            vocalActivityMask = ec.map { vocalFn(it.time) },
            mixInCandidates = mixInCandidates,
            mixOutCandidates = mixOutCandidates,
        )
    }

    @Test
    fun spokenAndLiveRegexIncludingUnicodeDashesAndMultiChunkMatchKotlin() {
        val cases = listOf(
            Triple("Live It Up", "Nicky Jam", ""),
            Triple("Lightning Crashes", "Live", "Throwing Copper"),
            Triple("Bohemian Rhapsody (Live)", "Queen", ""),
            Triple("Creep [Live]", "Radiohead", ""),
            Triple("Yellow (Live at Glastonbury 2016)", "Coldplay", ""),
            Triple("Song (Acoustic Live)", "Artist", ""),
            Triple("Song (Live atmosphere)", "Artist", ""),
            Triple("Song (Live!)", "Artist", ""),
            Triple("Hello - Live", "Adele", ""),
            Triple("Hello \u2013 Live from Royal Albert", "Adele", ""),
            Triple("Hello \u2014 Live version", "Adele", ""),
            Triple("Hello - Live\nbad", "Adele", ""),
            Triple("Song", "Artist", "Live at Wembley"),
            Triple("Song", "Artist", "Live: At The Hall"),
            Triple("Episode 12", "Some Podcast", ""),
            Triple("Chapter 1", "Narrator", "The Hobbit (Audiobook)"),
            Triple("Concert Film", "Band", ""),
            // Multi-chunk > 4096 UTF-16 chars exercising read_jchars chunking.
            Triple("a".repeat(5_000) + " (Live)", "Artist", ""),
            Triple("b".repeat(5_000) + " song", "Artist", ""),
        )
        for ((title, artist, album) in cases) {
            val info = TransitionTrackInfo(id = "t", durationMs = 180_000L, title = title, artist = artist, album = album)
            assertEquals(
                isSpokenOrLiveKotlin(info),
                isSpokenOrLiveForTest(title, artist, album),
                "mismatch for ($title, $artist, $album)",
            )
        }
        checkNativeMode()
    }

    @Test
    fun unicodeKeysRoundingEpsilonsGuardOrderAndAllPlannerBranchesMatchKotlin() {
        val aSharp = readyTrack(
            "a",
            120.0,
            "C♯ minor",
            mixInCandidates = listOf(MixCandidate(16.0, 0.9, "main_drop")),
            mixOutCandidates = listOf(MixCandidate(164.0, 0.85, "energy_cliff"), MixCandidate(152.0, 0.7, "outro_start")),
        )
        val bFlat = readyTrack(
            "b",
            122.0,
            "D♭ major",
            mixInCandidates = listOf(MixCandidate(16.0, 0.9, "main_drop")),
        )
        val infoA = TransitionTrackInfo("a", 180_000L, "Song A", "Artist A", "Album 1", "alb1")
        val infoB = TransitionTrackInfo("b", 180_000L, "Song B", "Artist A", "Album 1", "alb1")
        val infoLive = TransitionTrackInfo("b", 180_000L, "Song B (Live)", "Artist A", "Album 1", "alb1")

        // Guard order: albumSequential && sameAlbum && !hasInteriorMixOut BEFORE spoken/live BEFORE < 45s.
        val shortA = readyTrack("sa", 120.0, "C major", duration = 30.0)
        val shortB = readyTrack("sb", 120.0, "C major", duration = 30.0)
        val shortInfoA = TransitionTrackInfo("sa", 30_000L, "Track A", "Art", "Alb", "alb")
        val shortInfoB = TransitionTrackInfo("sb", 30_000L, "Track B (Live)", "Art", "Alb", "alb")
        for (albumSeq in listOf(false, true)) {
            assertEquals(
                planTransitionKotlin(shortA, shortB, shortInfoA, shortInfoB, 0.0, 30.0, mode = CrossfadeMode.SMART, albumSequential = albumSeq),
                planTransition(shortA, shortB, shortInfoA, shortInfoB, 0.0, 30.0, mode = CrossfadeMode.SMART, albumSequential = albumSeq),
            )
        }
        // Short interlude (15s..45s) non-live.
        val shortCleanB = TransitionTrackInfo("sb", 30_000L, "Clean", "Art", "Other")
        assertEquals(
            planTransitionKotlin(shortA, shortB, shortInfoA, shortCleanB, 25.0, 30.0, mode = CrossfadeMode.SMART),
            planTransition(shortA, shortB, shortInfoA, shortCleanB, 25.0, 30.0, mode = CrossfadeMode.SMART),
        )
        // Very short (< 15s), zero duration, standard mode, analysis mismatch fallback.
        for (dur in listOf(0.0, 10.0, 180.0)) {
            for (mode in listOf(CrossfadeMode.STANDARD, CrossfadeMode.SMART)) {
                assertEquals(
                    planTransitionKotlin(aSharp, bFlat, infoA, infoB, 170.0, dur, mode = mode),
                    planTransition(aSharp, bFlat, infoA, infoB, 170.0, dur, mode = mode),
                )
            }
        }
        assertEquals(
            planTransitionKotlin(aSharp.copy(trackId = "wrong"), bFlat, infoA, infoB, 170.0, 180.0, mode = CrossfadeMode.SMART),
            planTransition(aSharp.copy(trackId = "wrong"), bFlat, infoA, infoB, 170.0, 180.0, mode = CrossfadeMode.SMART),
        )
        // Spoken/live block with interior mix-out overriding albumSequential gapless.
        assertEquals(
            planTransitionKotlin(aSharp, bFlat, infoA, infoLive, 100.0, 180.0, mode = CrossfadeMode.SMART, albumSequential = true),
            planTransition(aSharp, bFlat, infoA, infoLive, 100.0, 180.0, mode = CrossfadeMode.SMART, albumSequential = true),
        )

        // WSOLA direct parity + phrase-switch + phrase-bar (8 & 16) + mixWindow clamp.
        assertEquals(
            planWsolaTransitionKotlin(aSharp, bFlat, 180.0, 180.0),
            planWsolaTransition(aSharp, bFlat, 180.0, 180.0),
        )
        for (adv in listOf(false, true)) {
            for (bars in listOf(0, 8, 16)) {
                for (mw in listOf(false, true)) {
                    for (t in listOf(100.0, 165.0)) {
                        assertEquals(
                            planTransitionKotlin(aSharp, bFlat, infoA, infoB, t, 180.0, mode = CrossfadeMode.SMART, advanced = adv, phraseBars = bars, mixWindow = mw),
                            planTransition(aSharp, bFlat, infoA, infoB, t, 180.0, mode = CrossfadeMode.SMART, advanced = adv, phraseBars = bars, mixWindow = mw),
                            "mismatch adv=$adv bars=$bars mw=$mw t=$t",
                        )
                    }
                }
            }
        }

        // Unmixable pair (far tempo + key clash / vocal conflict) + plain crossfade vocal reroute.
        val farA = readyTrack("fa", 100.0, "C major", vocalProb = 0.85, vocalFn = { 0.8 }, mixOutCandidates = listOf(MixCandidate(170.0, 0.9, "outro_start"), MixCandidate(155.0, 0.7, "energy_cliff")))
        val farB = readyTrack("fb", 160.0, "F♯ major", vocalProb = 0.85, vocalFn = { 0.8 })
        assertEquals(
            planTransitionKotlin(farA, farB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
            planTransition(farA, farB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
        )
        val plainA = farA.copy(beatConfidence = 0.01)
        assertEquals(
            planTransitionKotlin(plainA, farB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
            planTransition(plainA, farB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
        )

        // Adaptive overlap classic vs advanced, bass handoff vs sweep, calm energy scale (2x), and negative energy ignored.
        val calmA = readyTrack("ca", 120.0, "G major", energyFn = { if (it > 150.0) 0.2 else 1.0 }, lowFn = { 0.9 }, vocalProb = 0.1, vocalFn = { 0.05 })
        val calmB = readyTrack("cb", 156.0, "G major", energyFn = { if (it < 20.0) 0.2 else 1.0 }, lowFn = { 0.9 }, vocalProb = 0.1, vocalFn = { 0.05 })
        assertEquals(
            planTransitionKotlin(calmA, calmB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = false),
            planTransition(calmA, calmB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = false),
        )
        assertEquals(
            planTransitionKotlin(calmA, calmB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
            planTransition(calmA, calmB, null, null, 100.0, 180.0, mode = CrossfadeMode.SMART, advanced = true),
        )
        // fadeMs check (half toward +inf).
        val p = planTransition(aSharp, bFlat, infoA, infoB, 100.0, 180.0, mode = CrossfadeMode.SMART)
        val pk = planTransitionKotlin(aSharp, bFlat, infoA, infoB, 100.0, 180.0, mode = CrossfadeMode.SMART)
        assertEquals(pk.fadeMs, p.fadeMs)

        // Multi-chunk > 1024 doubles (> 8192 bytes) energy/low/downbeat curves.
        val longA = readyTrack("la", 120.0, "A minor", duration = 600.0, mixOut = 588.0)
        val longB = readyTrack("lb", 122.0, "E minor", duration = 600.0, mixOut = 588.0)
        assertEquals(
            planTransitionKotlin(longA, longB, null, null, 500.0, 600.0, mode = CrossfadeMode.SMART, advanced = true, mixWindow = true),
            planTransition(longA, longB, null, null, 500.0, 600.0, mode = CrossfadeMode.SMART, advanced = true, mixWindow = true),
        )
        checkNativeMode()
    }
}
