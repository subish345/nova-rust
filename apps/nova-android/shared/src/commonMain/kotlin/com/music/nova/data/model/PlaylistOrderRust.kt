package com.music.nova.data.model

/** Null requests the Kotlin fallback. An empty native result is still a valid result. */
internal expect object PlaylistOrderRust {
    fun moves(mappedTarget: IntArray): IntArray?
}
