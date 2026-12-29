package com.music.nova.playback

import com.music.nova.data.model.QueueTier
import com.music.nova.rust.NovaRust

/** Coarse JNI bridge for [QueueTimeline] pure index planners (`USER_QUEUE=0, CONTEXT=1, AUTOPLAY=2`). */
internal object QueueTimelineRust {
    private const val FEATURE = "queue_timeline"

    private fun encodeTiers(tiers: List<QueueTier>): IntArray =
        IntArray(tiers.size) { tiers[it].ordinal }

    private fun IntArray.toIntList(): List<Int> =
        if (size <= 1) emptyList() else List(size - 1) { this[it + 1] }

    fun findUserQueueInsertionIndex(tiers: IntArray, currentIndex: Int, isNext: Boolean): Int? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativeFindUserQueueInsertionIndex(tiers, currentIndex, isNext) ?: return@runOrNull null
            if (raw.size == 2 && raw[0] == 1) raw[1] else null
        }

    /** Returns `null` on fallback; wraps `JumpOrderPlan?` inside a 1-element sentinel holder. */
    fun computeJumpOrder(tiers: List<QueueTier>, currentIndex: Int, targetIndex: Int): Result<JumpOrderPlan?>? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativeComputeJumpOrder(encodeTiers(tiers), currentIndex, targetIndex)
                ?: return@runOrNull null
            if (raw.isEmpty()) return@runOrNull null
            when (raw[0]) {
                0 -> if (raw.size == 1) Result.success(null) else null
                1 -> {
                    if (raw.size < 4) return@runOrNull null
                    val pureSeek = when (raw[1]) {
                        0 -> false
                        1 -> true
                        else -> return@runOrNull null
                    }
                    val promote = when (raw[2]) {
                        0 -> false
                        1 -> true
                        else -> return@runOrNull null
                    }
                    val order = List(raw.size - 4) { raw[it + 4] }
                    Result.success(
                        JumpOrderPlan(
                            isPureSeek = pureSeek,
                            newOrderIndices = order,
                            newTargetIndex = raw[3],
                            promoteTargetToContext = promote,
                        ),
                    )
                }
                else -> null
            }
        }

    fun upcomingUserQueueIndices(tiers: List<QueueTier>, currentIndex: Int): List<Int>? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativeUpcomingUserQueueIndices(encodeTiers(tiers), currentIndex) ?: return@runOrNull null
            if (raw.isEmpty() || raw[0] != 1) return@runOrNull null
            raw.toIntList()
        }

    fun playedUserQueueIndices(tiers: List<QueueTier>, currentIndex: Int): List<Int>? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativePlayedUserQueueIndices(encodeTiers(tiers), currentIndex) ?: return@runOrNull null
            if (raw.isEmpty() || raw[0] != 1) return@runOrNull null
            raw.toIntList()
        }

    fun sectionedOrder(restored: List<Int>, upcoming: List<QueueTier>): List<Int>? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativeSectionedOrder(restored.toIntArray(), encodeTiers(upcoming))
                ?: return@runOrNull null
            if (raw.size != 1 + restored.size || raw[0] != 1) return@runOrNull null
            raw.toIntList()
        }

    fun avoidIdentityShuffle(original: List<Int>, shuffled: List<Int>): List<Int>? =
        NovaRust.runOrNull(FEATURE) {
            val raw = nativeAvoidIdentityShuffle(original.toIntArray(), shuffled.toIntArray())
                ?: return@runOrNull null
            if (raw.size != 1 + shuffled.size || raw[0] != 1) return@runOrNull null
            raw.toIntList()
        }

    private external fun nativeFindUserQueueInsertionIndex(
        tiers: IntArray,
        currentIndex: Int,
        isNext: Boolean,
    ): IntArray?

    private external fun nativeComputeJumpOrder(
        tiers: IntArray,
        currentIndex: Int,
        targetIndex: Int,
    ): IntArray?

    private external fun nativeUpcomingUserQueueIndices(
        tiers: IntArray,
        currentIndex: Int,
    ): IntArray?

    private external fun nativePlayedUserQueueIndices(
        tiers: IntArray,
        currentIndex: Int,
    ): IntArray?

    private external fun nativeSectionedOrder(
        restored: IntArray,
        upcoming: IntArray,
    ): IntArray?

    private external fun nativeAvoidIdentityShuffle(
        original: IntArray,
        shuffled: IntArray,
    ): IntArray?
}
