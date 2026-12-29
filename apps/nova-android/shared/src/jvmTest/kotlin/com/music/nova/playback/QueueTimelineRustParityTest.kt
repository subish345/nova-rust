package com.music.nova.playback

import com.music.nova.data.model.QueueTier
import com.music.nova.data.model.Song
import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class QueueTimelineRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("queue_timeline"), "No native queue_timeline call ran")
        }
    }

    private fun song(id: Int, tier: QueueTier) =
        Song(videoId = "s$id", title = "Song $id", artist = "A", thumbnailUrl = null, queueTier = tier)

    @Test
    fun allOperationsCoverOobNegativeWrappingAndIdentityBoundaries() {
        val tiers = listOf(
            QueueTier.CONTEXT,
            QueueTier.USER_QUEUE,
            QueueTier.CONTEXT,
            QueueTier.USER_QUEUE,
            QueueTier.CONTEXT,
            QueueTier.AUTOPLAY,
        )
        val timeline = tiers.mapIndexed { i, t -> song(i, t) }

        for (cur in listOf(Int.MIN_VALUE, -5, -1, 0, 1, 2, 5, 6, Int.MAX_VALUE)) {
            for (isNext in listOf(false, true)) {
                assertEquals(
                    QueueTimeline.findUserQueueInsertionIndexKotlin(timeline, cur, isNext),
                    QueueTimeline.findUserQueueInsertionIndex(timeline, cur, isNext),
                )
                assertEquals(
                    QueueTimeline.findUserQueueInsertionIndexKotlin(emptyList(), cur, isNext),
                    QueueTimeline.findUserQueueInsertionIndex(emptyList(), cur, isNext),
                )
            }
            assertEquals(
                QueueTimeline.upcomingUserQueueIndicesKotlin(tiers, cur),
                QueueTimeline.upcomingUserQueueIndices(tiers, cur),
            )
            assertEquals(
                QueueTimeline.playedUserQueueIndicesKotlin(tiers, cur),
                QueueTimeline.playedUserQueueIndices(tiers, cur),
            )
            for (tgt in listOf(-1, 0, 1, 2, 3, 5, 6)) {
                assertEquals(
                    QueueTimeline.computeJumpOrderKotlin(tiers, cur, tgt),
                    QueueTimeline.computeJumpOrder(tiers, cur, tgt),
                )
            }
        }

        val restored = listOf(5, 4, 3, 2, 1, 0)
        assertEquals(
            QueueTimeline.sectionedOrderKotlin(restored, tiers),
            QueueTimeline.sectionedOrder(restored, tiers),
        )
        assertEquals(
            QueueTimeline.avoidIdentityShuffleKotlin(listOf(1, 2, 3), listOf(1, 2, 3)),
            QueueTimeline.avoidIdentityShuffle(listOf(1, 2, 3), listOf(1, 2, 3)),
        )
        assertEquals(
            QueueTimeline.avoidIdentityShuffleKotlin(listOf(1, 2, 3), listOf(2, 1, 3)),
            QueueTimeline.avoidIdentityShuffle(listOf(1, 2, 3), listOf(2, 1, 3)),
        )
        assertEquals(
            QueueTimeline.avoidIdentityShuffleKotlin(listOf(7), listOf(7)),
            QueueTimeline.avoidIdentityShuffle(listOf(7), listOf(7)),
        )
        checkNativeMode()
    }

    @Test
    fun multiChunkOver2048IntsAndRandomizedMatchKotlin() {
        val random = Random(42)
        val bigTiers = List(2_500) {
            when (random.nextInt(3)) {
                0 -> QueueTier.USER_QUEUE
                1 -> QueueTier.CONTEXT
                else -> QueueTier.AUTOPLAY
            }
        }
        val bigRestored = bigTiers.indices.reversed().toList()
        assertEquals(
            QueueTimeline.computeJumpOrderKotlin(bigTiers, 100, 2_000),
            QueueTimeline.computeJumpOrder(bigTiers, 100, 2_000),
        )
        assertEquals(
            QueueTimeline.upcomingUserQueueIndicesKotlin(bigTiers, 500),
            QueueTimeline.upcomingUserQueueIndices(bigTiers, 500),
        )
        assertEquals(
            QueueTimeline.playedUserQueueIndicesKotlin(bigTiers, 2_000),
            QueueTimeline.playedUserQueueIndices(bigTiers, 2_000),
        )
        assertEquals(
            QueueTimeline.sectionedOrderKotlin(bigRestored, bigTiers),
            QueueTimeline.sectionedOrder(bigRestored, bigTiers),
        )
        assertEquals(
            QueueTimeline.avoidIdentityShuffleKotlin(bigRestored, bigRestored),
            QueueTimeline.avoidIdentityShuffle(bigRestored, bigRestored),
        )
        checkNativeMode()
    }
}
