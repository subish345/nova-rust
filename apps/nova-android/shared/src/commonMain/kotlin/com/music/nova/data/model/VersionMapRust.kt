package com.music.nova.data.model

/** Null requests the Kotlin fallback. */
internal expect object VersionMapRust {
    fun map(segments: LongArray, positionMs: Long): Long?
}
