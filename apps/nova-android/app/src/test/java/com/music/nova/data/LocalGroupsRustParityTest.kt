package com.music.nova.data

import com.music.nova.data.model.Song
import com.music.nova.data.settings.LocalMusicSort
import com.music.nova.download.DownloadedCollection
import com.music.nova.rust.NovaRust
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class LocalGroupsRustParityTest {
    private fun checkNativeMode() {
        if (System.getProperty("nova.rust.mode") == "required") {
            assertTrue("No native local_groups call ran", NovaRust.wasUsed("local_groups"))
        }
    }

    @Test
    fun parseSplitEdgeCasesColonsAndUnicodeMatchKotlin() {
        val ids = listOf(
            null,
            "",
            "local:downloads",
            "local:group:",
            "local:group:album:all",
            "local:group:album::x",
            "local:group:bogus:all:x",
            "local:group:album:all:",
            "local:group:artist:downloads:A:B:C",
            "local:group:folder:all:/storage/emulated/0/Music/Live: 2019",
            "local:group:album:sd_card:🎵:Mix:",
        )
        for (id in ids) {
            val expected = LocalGroups.parseKotlin(id)
            val actual = LocalGroups.parse(id)
            if (expected == null) {
                assertNull("Expected null for $id", actual)
            } else {
                assertEquals("kind for $id", expected.kind, actual?.kind)
                assertEquals("folderId for $id", expected.folderId, actual?.folderId)
                assertEquals("name for $id", expected.name, actual?.name)
            }
        }
        assertEquals("", LocalGroups.parse("local:group:album:all:")?.name)
        assertEquals("A:B:C", LocalGroups.parse("local:group:artist:downloads:A:B:C")?.name)
        assertEquals("🎵:Mix:", LocalGroups.parse("local:group:album:sd_card:🎵:Mix:")?.name)
        checkNativeMode()
    }

    @Test
    fun directoryAndReadablePathEdgeCasesMatchKotlin() {
        val paths = listOf(
            "song.mp3",
            "/song.mp3",
            "C:\\Music\\Rock\\a.mp3",
            "/storage/emulated/0/Music/Rock/a.mp3",
            "/storage/emulated/0//Music/Rock/a.mp3",
            "/storage/emulated/00/Music/Rock/a.mp3",
            "/storage/1A2B-3C4D/Music/c.flac",
            "/storage//Music/Rock/a.mp3",
            "///foo/bar.mp3",
            "/foo//bar.mp3",
            "/storage/emulated/0/Download/d.mp3",
            "/storage/emulated/0/" + "long_".repeat(1_000) + "/song.mp3",
        )
        val songs = paths.mapIndexed { idx, path ->
            Song(videoId = "s$idx", title = "T$idx", artist = "Artist", thumbnailUrl = null, localPath = path)
        }
        val expectedFolders = songs.groupBy { LocalGroups.directoryKotlin(it.localPath!!) }
            .mapNotNull { (dir, group) ->
                if (dir == null) return@mapNotNull null
                val title = dir.substringAfterLast('/').ifBlank { dir }
                val sub = with(LocalGroups) { dir.substringBeforeLast('/', "").readablePath() }
                LocalGroups.directoryPageId("local:all", dir) to (title to sub)
            }
            .sortedWith(compareBy<Pair<String, Pair<String, String>>> { it.second.first.lowercase(java.util.Locale.ROOT) }.thenBy { it.second.second })

        val actualFolders = LocalGroups.foldersOf("local:all", songs)
        assertEquals(
            expectedFolders,
            actualFolders.map { it.browseId to (it.title to it.subtitle) },
        )
        for (folder in actualFolders) {
            val expectedIds = songs.filter { LocalGroups.directoryKotlin(it.localPath!!) == LocalGroups.parseKotlin(folder.browseId)?.name }
                .sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.title })
                .map { it.videoId }
            assertEquals(expectedIds, LocalGroups.songsOf(folder.browseId, songs).map { it.videoId })
        }
        checkNativeMode()
    }

    @Test
    fun albumAllNullIdentityAndComparatorTieBreaksMatchKotlin() {
        val noTracks = listOf(
            Song("z", "Zeta", "Artist", null, albumName = "Alb", trackNumber = null),
            Song("a", "Alpha", "Artist", null, albumName = "Alb", trackNumber = null),
        )
        assertSame(noTracks, noTracks.sortedForAlbum())
        assertEquals(emptyList<Song>(), emptyList<Song>().sortedForAlbum())

        // Stability when distinct strings compare equal under CASE_INSENSITIVE_ORDER ("a" == "A").
        val mixed = listOf(
            Song("1", "b", "Artist", null, albumName = "Alb", trackNumber = null, localDateAddedSeconds = 50L, localDateModifiedSeconds = null),
            Song("2", "A", "Artist", null, albumName = "Alb", trackNumber = 1, localDateAddedSeconds = 100L, localDateModifiedSeconds = 10L),
            Song("3", "a", "Artist", null, albumName = "Alb", trackNumber = 1, localDateAddedSeconds = 100L, localDateModifiedSeconds = 10L),
            Song("4", "max", "Artist", null, albumName = "Alb", trackNumber = Int.MAX_VALUE, localDateAddedSeconds = Long.MIN_VALUE, localDateModifiedSeconds = 10L),
            Song("5", "B", "Artist", null, albumName = "Alb", trackNumber = null, localDateAddedSeconds = 50L, localDateModifiedSeconds = 20L),
        )
        assertEquals(mixed.sortedForAlbumKotlin(), mixed.sortedForAlbum())
        for (order in LocalMusicSort.entries) {
            assertEquals("order=$order", mixed.sortedForLibraryKotlin(order), mixed.sortedForLibrary(order))
        }

        // foldersOf subtitle tie-break must remain case-sensitive ("A" before "a").
        val sameTitleFolders = listOf(
            Song("lower", "X", "Artist", null, localPath = "/storage/a/Rock/x.mp3"),
            Song("upper", "Y", "Artist", null, localPath = "/storage/A/Rock/y.mp3"),
            Song("mid", "Z", "Artist", null, localPath = "/storage/B/Rock/z.mp3"),
        )
        assertEquals(
            listOf("A", "B", "a"),
            LocalGroups.foldersOf("local:all", sameTitleFolders).map { it.subtitle },
        )

        // albumsOf downloaded release leads, then Locale.ROOT lowercase.
        val tracks = listOf(
            Song("t1", "T1", "Art", null, albumName = "beta"),
            Song("t2", "T2", "Art", null, albumName = "Alpha"),
            Song("t3", "T3", "Art", null, albumName = "Zeta"),
        )
        val collections = listOf(
            DownloadedCollection("id1", "zeta", "", null, playlist = false, songs = listOf(tracks[2])),
            DownloadedCollection("id2", "gamma", "", null, playlist = true, songs = listOf(tracks[0])),
        )
        assertEquals(
            listOf("gamma", "zeta", "Alpha", "beta"),
            LocalGroups.albumsOf("local:downloads", tracks, collections).map { it.title },
        )
        // artistsOf Locale.ROOT sort.
        val artistSongs = listOf(
            Song("a1", "1", "zeta", null),
            Song("a2", "2", "Alpha", null),
            Song("a3", "3", "beta", null),
        )
        assertEquals(
            listOf("Alpha", "beta", "zeta"),
            LocalGroups.artistsOf("local:all", artistSongs).map { it.title },
        )
        checkNativeMode()
    }

    @Test
    fun multiChunkOver8KiBMatchesKotlin() {
        val songs = List(2_200) { i ->
            Song(
                videoId = "v$i",
                title = "Title ${(i * 37) % 199}",
                artist = "Artist ${i % 50}",
                thumbnailUrl = null,
                albumName = "Album ${i % 10}",
                trackNumber = if (i % 5 == 0) null else (i * 13) % 40,
                localDateAddedSeconds = ((i * 29) % 500).toLong(),
                localDateModifiedSeconds = ((i * 11) % 300).toLong(),
            )
        }
        assertEquals(songs.sortedForAlbumKotlin(), songs.sortedForAlbum())
        for (order in LocalMusicSort.entries) {
            assertEquals(songs.sortedForLibraryKotlin(order), songs.sortedForLibrary(order))
        }
        checkNativeMode()
    }
}
