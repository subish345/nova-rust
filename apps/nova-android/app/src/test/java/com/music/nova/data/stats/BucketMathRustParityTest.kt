package com.music.nova.data.stats

import com.music.nova.rust.NovaRust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BucketMathRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native bucket_math call ran", NovaRust.wasUsed("bucket_math"))
        }
    }

    private fun assertBucketEquals(expected: StoredBucket, actual: StoredBucket) {
        assertEquals(expected, actual)
        // Also assert LinkedHashMap iteration order explicitly (Map.equals ignores order).
        assertEquals(expected.days.entries.toList(), actual.days.entries.toList())
        assertEquals(expected.moodCounts.entries.toList(), actual.moodCounts.entries.toList())
        assertEquals(expected.trackDays?.entries?.toList(), actual.trackDays?.entries?.toList())
        assertEquals(expected.artistDays?.entries?.toList(), actual.artistDays?.entries?.toList())
        assertEquals(expected.albumDays?.entries?.toList(), actual.albumDays?.entries?.toList())
        assertEquals(expected.tracks.size, actual.tracks.size)
        for (i in expected.tracks.indices) {
            assertEquals(expected.tracks[i].days.entries.toList(), actual.tracks[i].days.entries.toList())
        }
        assertEquals(expected.artists.size, actual.artists.size)
        for (i in expected.artists.indices) {
            assertEquals(expected.artists[i].days.entries.toList(), actual.artists[i].days.entries.toList())
        }
        assertEquals(expected.albums.size, actual.albums.size)
        for (i in expected.albums.indices) {
            assertEquals(expected.albums[i].days.entries.toList(), actual.albums[i].days.entries.toList())
        }
    }

    @Test
    fun overflowWrappingNegativeClampAndMinusQuirksMatchKotlin() {
        val aDays = linkedMapOf(
            "2026-11-05" to DayStats(Long.MAX_VALUE, Int.MAX_VALUE),
            "2026-11-02" to DayStats(Long.MIN_VALUE, Int.MIN_VALUE),
            "2026-11-09" to DayStats(0L, 0),
        )
        val a = StoredBucket(
            version = 2,
            month = "2026-11",
            tracks = listOf(
                TrackEntry(
                    id = "t1", title = "First", artist = "A", album = null, albumId = "",
                    artistId = null, art = null, ms = Long.MAX_VALUE, plays = Int.MAX_VALUE,
                    last = 50L, skips = 7, earlySkips = 3, lastSkippedAt = 123L,
                    days = aDays,
                ),
                // Duplicate id in `a` to check plus merges while minus does not dedupe `a`.
                TrackEntry(
                    id = "t1", title = "Second", artist = "B", album = "Filled", albumId = "alb2",
                    artistId = "art2", art = "pic2", ms = 1L, plays = 1,
                    last = 80L, skips = 2, earlySkips = 1, lastSkippedAt = 200L,
                    days = linkedMapOf("2026-11-01" to DayStats(10L, 1)),
                ),
                // Absent from `b` with zero counters: minus keeps verbatim.
                TrackEntry(
                    id = "keepZero", title = "Zero", artist = "Z", ms = 0L, plays = 0,
                    days = linkedMapOf("2026-11-03" to DayStats(0L, 0)),
                ),
                // Wraps past MIN_VALUE on minus when subtracting -1, then clamps to 0 and drops.
                TrackEntry(
                    id = "wrapDrop", title = "Wrap", artist = "W", ms = Long.MAX_VALUE, plays = Int.MAX_VALUE,
                    days = linkedMapOf("2026-11-03" to DayStats(Long.MAX_VALUE, Int.MAX_VALUE)),
                ),
            ),
            artists = listOf(
                NameEntry(name = "Artist & Guest", ms = 500L, plays = 2, skips = 4, earlySkips = 2, art = null, id = null, days = linkedMapOf("2026-11-02" to DayStats(500L, 2))),
                NameEntry(name = "artist", ms = 100L, plays = 1, skips = 1, earlySkips = 1, art = "aArt", id = "aId"),
            ),
            albums = listOf(
                NameEntry(name = "Alb", sub = "S", id = null, ms = 300L, plays = 3, skips = 5, earlySkips = 2),
                NameEntry(name = "alb", sub = "s", id = null, ms = 100L, plays = 1),
            ),
            hours = listOf(Long.MAX_VALUE, Long.MIN_VALUE, 10L), // shorter than 24
            days = linkedMapOf(9 to 100L, 2 to Long.MAX_VALUE, 5 to 50L),
            trackDays = linkedMapOf("2026-11-09" to DayStats(50L, 2), "2026-11-01" to DayStats(10L, 0)),
            artistDays = emptyMap(),
            albumDays = null,
            moodCounts = linkedMapOf("focus" to 2, "chill" to Int.MAX_VALUE),
        )
        val b = StoredBucket(
            version = 7,
            month = "2026-11",
            tracks = listOf(
                // Duplicate id in `b`: minus `associateBy` keeps LAST entry.
                TrackEntry(id = "t1", title = "Old1", artist = "O1", ms = 999L, plays = 99, skips = 9, earlySkips = 9, last = 999L),
                TrackEntry(
                    id = "t1", title = "Old2", artist = "O2", ms = 10L, plays = 2,
                    skips = 1, earlySkips = 1, last = 10L, lastSkippedAt = 10L,
                    days = linkedMapOf("2026-11-05" to DayStats(1L, 1), "2026-11-02" to DayStats(1L, 1)),
                ),
                TrackEntry(
                    id = "wrapDrop", title = "WrapOld", artist = "W", ms = -1L, plays = -1,
                    days = linkedMapOf("2026-11-03" to DayStats(-1L, -1)),
                ),
                TrackEntry(id = "onlyB", title = "B", artist = "B", art = "bArt", ms = 5L, plays = 1),
            ),
            artists = listOf(
                NameEntry(name = "Artist", ms = 999L, plays = 9),
                NameEntry(name = "Artist", ms = 50L, plays = 1, skips = 3, earlySkips = 1),
            ),
            albums = listOf(
                NameEntry(name = "ALB", sub = "S", ms = 400L, plays = 4),
            ),
            hours = List(26) { index ->
                when (index) {
                    0 -> 1L
                    1 -> -1L
                    2 -> 20L
                    else -> 0L
                }
            },
            days = linkedMapOf(2 to 1L, 7 to 77L, 5 to 50L),
            trackDays = linkedMapOf("2026-11-01" to DayStats(10L, 0), "2026-11-04" to DayStats(3L, 1)),
            artistDays = null,
            albumDays = null,
            moodCounts = linkedMapOf("energy" to 4, "chill" to 1, "focus" to 3),
        )

        val expectedSum = BucketMath.plusKotlin(a, b)
        val actualSum = BucketMath.plus(a, b)
        assertBucketEquals(expectedSum, actualSum)
        assertEquals(7, actualSum.version)
        assertEquals(Long.MIN_VALUE, actualSum.hours[0])
        assertEquals(listOf(9, 2, 5, 7), actualSum.days.keys.toList())
        assertEquals(listOf("focus", "chill", "energy"), actualSum.moodCounts.keys.toList())
        assertEquals(Int.MIN_VALUE, actualSum.moodCounts["chill"])
        assertEquals("", actualSum.tracks.first().albumId) // empty string is non-null, not replaced
        assertEquals("Filled", actualSum.tracks.first().album)
        assertNull(actualSum.albumDays)
        assertEquals(emptyMap<String, DayStats>(), actualSum.artistDays)

        // Confirm inputs were not mutated and DayStats objects are independent.
        assertEquals(Long.MAX_VALUE, a.tracks.first().ms)
        assertNotSame(a.trackDays?.get("2026-11-09"), actualSum.trackDays?.get("2026-11-09"))

        val expectedDiff = BucketMath.minusKotlin(a, b)
        val actualDiff = BucketMath.minus(a, b)
        assertBucketEquals(expectedDiff, actualDiff)
        assertEquals(2, actualDiff.version) // keeps a.version
        assertTrue(actualDiff.moodCounts.isEmpty()) // drops moodCounts
        assertEquals(7, actualDiff.tracks.first().skips) // does not subtract skips
        assertEquals(3, actualDiff.tracks.first().earlySkips) // does not subtract earlySkips
        assertEquals(50L, actualDiff.tracks.first().last)
        assertEquals(123L, actualDiff.tracks.first().lastSkippedAt)
        assertEquals(listOf(9, 2), actualDiff.days.keys.toList())
        assertNull(actualDiff.albumDays)
        assertEquals(emptyMap<String, DayStats>(), actualDiff.artistDays)

        // null vs empty day maps in plus/minus
        val nullMaps = StoredBucket(month = "2026-11")
        val emptyMaps = StoredBucket(
            month = "2026-11",
            trackDays = emptyMap(),
            artistDays = emptyMap(),
            albumDays = emptyMap(),
        )
        assertBucketEquals(BucketMath.plusKotlin(nullMaps, emptyMaps), BucketMath.plus(nullMaps, emptyMaps))
        assertEquals(emptyMap<String, DayStats>(), BucketMath.plus(nullMaps, emptyMaps).trackDays)
        assertBucketEquals(BucketMath.plusKotlin(nullMaps, nullMaps), BucketMath.plus(nullMaps, nullMaps))
        assertNull(BucketMath.plus(nullMaps, nullMaps).trackDays)
        assertBucketEquals(BucketMath.minusKotlin(nullMaps, emptyMaps), BucketMath.minus(nullMaps, emptyMaps))
        assertNull(BucketMath.minus(nullMaps, emptyMaps).trackDays)
        assertBucketEquals(BucketMath.minusKotlin(emptyMaps, nullMaps), BucketMath.minus(emptyMaps, nullMaps))
        assertEquals(emptyMap<String, DayStats>(), BucketMath.minus(emptyMaps, nullMaps).trackDays)

        // isEmpty ignores artists, albums, *Days, and moodCounts.
        val ignoredOnly = StoredBucket(
            month = "2026-11",
            artists = listOf(NameEntry(name = "A", ms = 999L, plays = 9)),
            albums = listOf(NameEntry(name = "B", ms = 999L, plays = 9)),
            days = mapOf(1 to 0L),
            trackDays = mapOf("2026-11-01" to DayStats(100L, 1)),
            artistDays = mapOf("2026-11-01" to DayStats(100L, 1)),
            albumDays = mapOf("2026-11-01" to DayStats(100L, 1)),
            moodCounts = mapOf("happy" to 5),
        )
        assertEquals(BucketMath.isEmptyKotlin(ignoredOnly), BucketMath.isEmpty(ignoredOnly))
        assertTrue(BucketMath.isEmpty(ignoredOnly))
        val nonEmptyDay = ignoredOnly.copy(days = mapOf(1 to 1L))
        assertEquals(BucketMath.isEmptyKotlin(nonEmptyDay), BucketMath.isEmpty(nonEmptyDay))
        checkNativeMode()
    }

    @Test
    fun multiChunkOver8KiBMatchesKotlin() {
        fun makeBucket(prefix: String, offset: Long, version: Int): StoredBucket {
            val tracks = List(260) { i ->
                val id = if (i % 2 == 0) "shared_$i" else "${prefix}_$i"
                TrackEntry(
                    id = id,
                    title = "Song $id",
                    artist = "Artist ${i % 20}",
                    album = if (i % 3 == 0) null else "Album ${i % 15}",
                    ms = 1_000L + i * 17L + offset,
                    plays = (i % 5) + 1,
                    skips = i % 3,
                    earlySkips = i % 2,
                    days = linkedMapOf(
                        "2026-11-${"%02d".format((i % 28) + 1)}" to DayStats(500L + i, 1),
                        "2026-11-${"%02d".format(((i + 7) % 28) + 1)}" to DayStats(250L + i, i % 2),
                    ),
                )
            }
            val artists = List(40) { i ->
                NameEntry(name = "Artist $i", ms = 10_000L + i + offset, plays = i + 1)
            }
            val albums = List(40) { i ->
                NameEntry(name = "Album $i", sub = "Artist $i", ms = 5_000L + i + offset, plays = i + 1)
            }
            return StoredBucket(
                version = version,
                month = "2026-11",
                tracks = tracks,
                artists = artists,
                albums = albums,
                hours = List(24) { it * 100L + offset },
                days = (1..28).associateWith { it * 1_000L + offset },
                trackDays = (1..28).associate { "2026-11-${"%02d".format(it)}" to DayStats(it * 100L + offset, it) },
                artistDays = emptyMap(),
                albumDays = null,
                moodCounts = (0 until 15).associate { "mood_$it" to it + 1 },
            )
        }

        val a = makeBucket("a", 500L, 4)
        val b = makeBucket("b", 120L, 2)
        assertBucketEquals(BucketMath.plusKotlin(a, b), BucketMath.plus(a, b))
        assertBucketEquals(BucketMath.minusKotlin(a, b), BucketMath.minus(a, b))
        assertEquals(BucketMath.isEmptyKotlin(a), BucketMath.isEmpty(a))
        checkNativeMode()
    }
}
