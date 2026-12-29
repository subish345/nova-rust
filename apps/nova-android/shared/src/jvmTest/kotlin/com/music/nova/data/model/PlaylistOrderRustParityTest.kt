package com.music.nova.data.model

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class PlaylistOrderRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue(NovaRust.wasUsed("playlist_order"), "No native playlist_order call ran")
        }
    }

    @Test
    fun emptyIdentityDuplicatesAndMismatchesMatchKotlin() {
        val cases = listOf(
            emptyList<String>() to emptyList(),
            listOf("a") to listOf("a"),
            listOf("a", "a") to listOf("a", "a"),
            listOf("a", "a") to listOf("a", "b"),
            listOf("a", "b") to listOf("a", "b", "c"),
            listOf("a", "b") to listOf("a", "c"),
            listOf("a", "b", "c") to listOf("a", "b", "c"),
        )
        for ((current, target) in cases) {
            assertEquals(playlistMovesKotlin(current, target), playlistMoves(current, target))
        }
        // Trigger a real reorder so required mode confirms native execution below.
        val moved = playlistMoves(listOf("a", "b"), listOf("b", "a"))
        assertEquals(playlistMovesKotlin(listOf("a", "b"), listOf("b", "a")), moved)
        checkNativeMode()
    }

    @Test
    fun singleMovesReversalsAndTieBreakingMatchKotlin() {
        val cases = listOf(
            listOf("a", "b", "c", "d") to listOf("d", "a", "b", "c"),
            listOf("a", "b", "c", "d") to listOf("b", "c", "d", "a"),
            listOf("a", "b", "c", "d", "e") to listOf("e", "d", "c", "b", "a"),
            listOf("0", "1", "2", "3") to listOf("2", "0", "3", "1"),
            listOf("0", "1", "2", "3") to listOf("1", "0", "3", "2"),
        )
        for ((current, target) in cases) {
            assertEquals(playlistMovesKotlin(current, target), playlistMoves(current, target))
        }
        checkNativeMode()
    }

    @Test
    fun randomizedPermutationsUpTo500MatchKotlin() {
        val random = Random(301)
        for (size in listOf(2, 3, 5, 10, 30, 100, 500)) {
            val current = List(size) { "id-$it" }
            val repeats = if (size >= 500) 5 else 30
            repeat(repeats) {
                val target = current.shuffled(random)
                assertEquals(
                    playlistMovesKotlin(current, target),
                    playlistMoves(current, target),
                    "size=$size",
                )
            }
        }
        checkNativeMode()
    }
}
