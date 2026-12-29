package com.music.nova.data.model

import com.music.nova.rust.NovaRust

internal actual object VersionMapRust {
    actual fun map(segments: LongArray, positionMs: Long): Long? = NovaRust.runOrNull("version_map") {
        if (segments.isEmpty() || segments.size % 3 != 0) return@runOrNull null
        nativeMap(segments, positionMs)?.takeIf { it.size == 1 }?.get(0)
    }

    private external fun nativeMap(segments: LongArray, positionMs: Long): LongArray?
}
