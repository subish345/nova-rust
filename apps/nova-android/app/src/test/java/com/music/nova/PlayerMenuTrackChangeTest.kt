package com.music.nova

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayerMenuTrackChangeTest {

    @Test
    fun `player overflow menu dismisses when active track changes`() {
        assertTrue(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = "track-a",
                playerVideoId = "track-b",
            ),
        )
    }

    @Test
    fun `player overflow menu dismisses when playback clears`() {
        assertTrue(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = "track-a",
                playerVideoId = null,
            ),
        )
    }

    @Test
    fun `player overflow menu stays open for matching track`() {
        assertFalse(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = "track-a",
                playerVideoId = "track-a",
            ),
        )
    }

    @Test
    fun `player overflow menu stays open during matching optimistic version swap`() {
        assertFalse(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = "track-a-audio",
                playerVideoId = "track-a-video",
                optimisticVersionVideoId = "track-a-audio",
            ),
        )
    }

    @Test
    fun `player overflow menu dismisses when track changes away during unrelated optimistic swap`() {
        assertTrue(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = "track-a",
                playerVideoId = "track-b",
                optimisticVersionVideoId = "track-b-audio",
            ),
        )
    }

    @Test
    fun `queue item menu stays open when active track changes`() {
        assertFalse(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = true,
                menuVideoId = "queued-track",
                playerVideoId = "track-b",
            ),
        )
    }

    @Test
    fun `page menu stays open when active track changes`() {
        assertFalse(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = false,
                menuFromQueue = false,
                menuVideoId = "list-track",
                playerVideoId = "track-b",
            ),
        )
    }

    @Test
    fun `closed menu does not trigger dismiss`() {
        assertFalse(
            shouldDismissPlayerMenuOnTrackChange(
                menuFromPlayer = true,
                menuFromQueue = false,
                menuVideoId = null,
                playerVideoId = "track-b",
            ),
        )
    }
}
