package com.music.nova.playback

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Compare the running QueueWindow with Nova 1.10.1's Kotlin shuffle, including saved queues. */
class QueueRustParityTest {
    private val seeds = listOf(0L, -1L, Long.MIN_VALUE, Long.MAX_VALUE, 1234L, 0x123456789abcdefL)

    @Test
    fun selectedTrackAndNewPagesMatchKotlin() {
        for (seed in seeds) {
            for (size in listOf(1, 2, 3, 4, 7, 8, 9, 25, 32, 33, 101, 10_000)) {
                val anchor = size / 2
                val window = QueueWindow(size, seed).startAt(anchor, shuffle = true)
                val initial = listOf(anchor) + (0 until size).filter { it != anchor }.shuffled(Random(seed))
                assertEquals(initial, window.order)

                // Restoring the queue must retain the exact shuffle seed for late-arriving pages.
                val restored = QueueWindow.restore(window.snapshot())
                val newSize = size + 17
                val pageSeed = seed xor newSize.toLong() xor (size.toLong() shl 32)
                restored.extendTo(newSize)
                assertEquals(initial + (size until newSize).shuffled(Random(pageSeed)), restored.order)
                assertEquals(anchor, restored.currentCanonicalIndex)
            }
        }
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("queue"), "No native queue operation ran")
        }
    }

    @Test
    fun repeatPlansAndLaterPageGrowthMatchKotlin() {
        for (seed in seeds) {
            for (size in listOf(1, 2, 3, 8, 17, 32)) {
                val window = QueueWindow(size, seed).startAt(0, shuffle = true)
                var previous = window.order.last()
                val expected = (1L..4L).map { cycle ->
                    val cycleSeed = seed xor (cycle * -7046029254386353131L)
                    val order = (0 until size).shuffled(Random(cycleSeed)).toMutableList()
                    if (order.size > 1 && order.first() == previous) {
                        order[0] = order[1]
                        order[1] = previous
                    }
                    previous = order.last()
                    QueueWindowCycleSnapshot(cycle, order)
                }
                window.slice(fromPos = size, count = 4 * size, repeatAll = true)
                assertEquals(expected, window.snapshot().plannedCycles)

                val newSize = size + 5
                window.extendTo(newSize)
                val extended = expected.map { snapshot ->
                    val pageSeed = seed xor (snapshot.cycleId * -3335678366873096957L) xor
                        newSize.toLong() xor (size.toLong() shl 32)
                    snapshot.copy(order = snapshot.order + (size until newSize).shuffled(Random(pageSeed)))
                }
                assertEquals(extended, window.snapshot().plannedCycles)
                assertEquals(0L, window.cycleId)
            }
        }
    }
}
