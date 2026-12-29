package com.music.nova.data.model

import com.music.nova.rust.NovaRust

internal actual object PlaylistOrderRust {
    actual fun moves(mappedTarget: IntArray): IntArray? = NovaRust.runOrNull("playlist_order") {
        val out = nativeMoves(mappedTarget) ?: return@runOrNull null
        if (mappedTarget.isEmpty()) {
            return@runOrNull if (out.isEmpty()) out else null
        }
        if (out.size >= mappedTarget.size) return@runOrNull null
        var previous = mappedTarget.size
        for (index in out) {
            if (index !in 0 until previous) return@runOrNull null
            previous = index
        }
        out
    }

    private external fun nativeMoves(mappedTarget: IntArray): IntArray?
}
