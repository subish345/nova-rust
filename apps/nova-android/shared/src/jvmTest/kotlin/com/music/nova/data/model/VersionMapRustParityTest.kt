package com.music.nova.data.model

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class VersionMapRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("version_map"), "No native version_map call ran")
        }
    }

    @Test
    fun boundariesTiesAndUnsortedSegmentsMatchKotlin() {
        val map = VersionTimeMap(
            listOf(
                VersionTimeMap.Segment(fromStartMs = 90_000L, toStartMs = 60_000L, durationMs = 60_000L),
                VersionTimeMap.Segment(fromStartMs = 10_000L, toStartMs = 0L, durationMs = 60_000L),
                VersionTimeMap.Segment(fromStartMs = 10_000L, toStartMs = 999L, durationMs = 5_000L),
            ),
        )
        val positions = listOf(
            Long.MIN_VALUE, -1L, 0L, 9_999L, 10_000L, 10_001L, 69_999L,
            70_000L, 89_999L, 90_000L, 149_999L, 150_000L, Long.MAX_VALUE,
        )
        for (pos in positions) {
            assertEquals(map.mapKotlin(pos), map.map(pos), "pos=$pos")
        }

        // Also pass unsorted tied segments straight through VersionMapRust in native mode
        // to verify the native stable sort; in kotlin mode the bridge returns null to trigger fallback.
        val rawUnsorted = longArrayOf(
            90_000L, 60_000L, 60_000L,
            10_000L, 0L, 60_000L,
            10_000L, 999L, 5_000L,
        )
        if (System.getProperty("nova.rust.mode") == "required") {
            for (pos in positions) {
                assertEquals(map.mapKotlin(pos), VersionMapRust.map(rawUnsorted, pos), "raw pos=$pos")
            }
            assertTrue(NovaRust.wasUsed("version_map"), "No native version_map call ran")
        } else {
            assertEquals(null, VersionMapRust.map(rawUnsorted, 0L))
        }
    }

    @Test
    fun wrappingLongArithmeticMatchesKotlin() {
        val cases = listOf(
            VersionTimeMap(listOf(VersionTimeMap.Segment(Long.MIN_VALUE, Long.MAX_VALUE, 10L))),
            VersionTimeMap(listOf(VersionTimeMap.Segment(0L, 50L, -5L))),
            VersionTimeMap(listOf(VersionTimeMap.Segment(Long.MAX_VALUE - 5L, Long.MIN_VALUE + 3L, 20L))),
        )
        val positions = listOf(Long.MIN_VALUE, Long.MIN_VALUE + 5L, -10L, 0L, 5L, Long.MAX_VALUE - 1L, Long.MAX_VALUE)
        for (map in cases) {
            for (pos in positions) {
                assertEquals(map.mapKotlin(pos), map.map(pos), "map=${map.segments}, pos=$pos")
            }
        }
        checkNativeMode()
    }

    @Test
    fun randomizedSegmentMapsMatchKotlin() {
        val random = Random(302)
        repeat(150) {
            val segments = List(random.nextInt(1, 12)) {
                VersionTimeMap.Segment(
                    fromStartMs = random.nextLong(-10_000L, 300_000L),
                    toStartMs = random.nextLong(-10_000L, 300_000L),
                    durationMs = random.nextLong(-500L, 90_000L),
                )
            }
            val map = VersionTimeMap(segments)
            repeat(10) {
                val pos = random.nextLong(-20_000L, 350_000L)
                assertEquals(map.mapKotlin(pos), map.map(pos))
            }
        }
        checkNativeMode()
    }
}
