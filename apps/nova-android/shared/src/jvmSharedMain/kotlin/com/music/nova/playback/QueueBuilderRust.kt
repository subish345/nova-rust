package com.music.nova.playback

import com.music.nova.data.model.Song
import com.music.nova.playback.smart.TrackAnalysis
import com.music.nova.rust.NovaRust
import java.util.Locale

/** Coarse JNI bridge for [QueueBuilder.orderForSmoothMix]. */
internal object QueueBuilderRust {
    private const val FEATURE = "queue_builder"

    fun orderForSmoothMix(
        anchor: Song?,
        tracks: List<Song>,
        analyses: (String) -> TrackAnalysis?,
        limit: Int,
        leadArtistOf: (Song) -> String?,
        meanEnergyOf: (TrackAnalysis) -> Double,
        camelotOf: (String) -> Pair<Int, Char>?,
    ): List<Song>? = NovaRust.runOrNull(FEATURE) {
        val artistIds = HashMap<String, Int>()
        val albumIds = HashMap<String, Int>()

        fun internArtist(name: String?): Int {
            if (name == null) return -1
            return artistIds.getOrPut(name) { artistIds.size }
        }

        fun internAlbum(raw: String?): Int {
            val key = raw?.lowercase(Locale.ROOT)?.trim()?.takeIf { it.isNotEmpty() } ?: return -1
            return albumIds.getOrPut(key) { albumIds.size }
        }

        val anchorAnalysis = anchor?.videoId?.let(analyses)?.takeIf { it.status == TrackAnalysis.STATUS_READY }
        val anchorCam = anchorAnalysis?.key?.let(camelotOf)
        val anchorArtistId = internArtist(anchor?.let(leadArtistOf))
        val anchorAlbumId = internAlbum(anchor?.albumName)
        val anchorArr = doubleArrayOf(
            if (anchorAnalysis != null) 1.0 else 0.0,
            anchorAnalysis?.bpm ?: Double.NaN,
            (anchorCam?.first ?: -1).toDouble(),
            when (anchorCam?.second) {
                'A' -> 0.0
                'B' -> 1.0
                else -> -1.0
            },
            anchorAnalysis?.let(meanEnergyOf) ?: Double.NaN,
            anchorArtistId.toDouble(),
            anchorAlbumId.toDouble(),
        )

        val n = tracks.size
        if (n > Int.MAX_VALUE / 4) return@runOrNull null
        val candReady = ByteArray(n)
        val candBpms = DoubleArray(n)
        val candEnergies = DoubleArray(n)
        val candMeta = IntArray(n * 4)
        for (i in 0 until n) {
            val song = tracks[i]
            val analysis = analyses(song.videoId)?.takeIf { it.status == TrackAnalysis.STATUS_READY }
            val cam = analysis?.key?.let(camelotOf)
            candReady[i] = if (analysis != null) 1 else 0
            candBpms[i] = analysis?.bpm ?: Double.NaN
            candEnergies[i] = analysis?.let(meanEnergyOf) ?: Double.NaN
            val base = i * 4
            candMeta[base] = cam?.first ?: -1
            candMeta[base + 1] = when (cam?.second) {
                'A' -> 0
                'B' -> 1
                else -> -1
            }
            candMeta[base + 2] = internArtist(leadArtistOf(song))
            candMeta[base + 3] = internAlbum(song.albumName)
        }

        val countsAndLimit = intArrayOf(artistIds.size, albumIds.size, limit)
        val raw = nativeOrderForSmoothMix(
            anchor = anchorArr,
            candReady = candReady,
            candBpms = candBpms,
            candEnergies = candEnergies,
            candMeta = candMeta,
            countsAndLimit = countsAndLimit,
        ) ?: return@runOrNull null
        if (raw.isEmpty() || raw[0] != 1) return@runOrNull null
        val count = raw.size - 1
        val expected = minOf(n, limit.coerceAtLeast(0))
        if (count != expected) return@runOrNull null
        val out = ArrayList<Song>(count)
        for (i in 1 until raw.size) {
            val idx = raw[i]
            if (idx !in tracks.indices) return@runOrNull null
            out.add(tracks[idx])
        }
        out
    }

    private external fun nativeOrderForSmoothMix(
        anchor: DoubleArray,
        candReady: ByteArray,
        candBpms: DoubleArray,
        candEnergies: DoubleArray,
        candMeta: IntArray,
        countsAndLimit: IntArray,
    ): IntArray?
}
