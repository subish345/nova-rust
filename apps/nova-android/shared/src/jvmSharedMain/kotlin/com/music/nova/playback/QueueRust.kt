package com.music.nova.playback

import com.music.nova.rust.NovaRust

/** One native call per shuffled cycle or newly appended range. No song data crosses JNI. */
internal object QueueRust {
    fun order(
        seed: Long,
        size: Int,
        first: Int = 0,
        anchor: Int? = null,
        previousFinal: Int? = null,
    ): IntArray? = NovaRust.runOrNull("queue") {
        nativeOrder(seed, first, size, anchor ?: -1, previousFinal ?: -1)
            ?.takeIf { it.size == size - first }
    }

    private external fun nativeOrder(
        seed: Long,
        first: Int,
        end: Int,
        anchor: Int,
        previousFinal: Int,
    ): IntArray?
}
