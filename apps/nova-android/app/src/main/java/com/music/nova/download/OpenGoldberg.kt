package com.music.nova.download

import com.music.nova.data.model.Song
import java.security.DigestOutputStream
import java.security.MessageDigest

/** CC0 piano recording by Kimiko Ishizaka. https://archive.org/details/OpenGoldbergVariations */
internal object OpenGoldberg {
    const val PREFIX = "nova:goldberg:"
    const val ALBUM = "Open Goldberg Variations"
    const val ARTIST = "Kimiko Ishizaka"
    const val COVER = "https://archive.org/services/img/OpenGoldbergVariations"

    class Track(number: Int, title: String, duration: String, val size: Long, val checksum: String, file: String) {
        val song = Song(PREFIX + number, title, ARTIST, COVER, duration, albumName = ALBUM)
        val url = "https://archive.org/download/OpenGoldbergVariations/$file"

        // Keep the original metadata and audio intact. Compare against the
        // published archive digest before the pending file becomes visible.
        fun route() = Downloads.Route(
            extension = "flac", mimeType = "audio/flac", describe = ALBUM,
            downloadFormat = "24-bit FLAC", taggable = false,
        ) { sink, progress ->
            val digest = MessageDigest.getInstance("SHA-1")
            val bytes = Downloader.fetchDirect(url, emptyMap(), DigestOutputStream(sink, digest), progress)
            check(bytes == size && digest.digest().joinToString("") { "%02x".format(it) } == checksum) {
                "The file did not match the archive. Please retry."
            }
        }
    }

    // The archive combines variations 27 and 28 in one recording.
    val tracks = listOf(
        Track(1, "Aria", "5:00", 81564398L, "d5e35c2d11b70a7f4ab0ba476bea51a52ce05bfe",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2001%20Aria.flac"),
        Track(2, "Variation 1", "1:55", 34028275L, "39500650e561bce3dfb302f862d6005b4d99c548",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2002%20Variatio%201%20a%201%20Clav..flac"),
        Track(3, "Variation 2", "2:04", 34738199L, "fa628916ef33f1e0c83788ba3ba34208039a3566",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2003%20Variatio%202%20a%201%20Clav..flac"),
        Track(4, "Variation 3", "1:57", 33537851L, "d2990fa4d07a7e2e75cd1825c127496b9e2519bf",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2004%20Variatio%203%20a%201%20Clav.%20Canone%20all%20Unisuono.flac"),
        Track(5, "Variation 4", "1:09", 19963388L, "336565dfc01932980923ba966ca4b6093f8825f3",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2005%20Variatio%204%20a%201%20Clav..flac"),
        Track(6, "Variation 5", "1:34", 27421353L, "a0fd485e195c488550b58bcf0b75161a2cee62a7",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2006%20Variatio%205%20a%201%20ovvero%202%20Clav..flac"),
        Track(7, "Variation 6", "1:38", 27414209L, "935e12d3ad5a92edb024cc34466b8740efd82856",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2007%20Variatio%206%20a%201%20Clav.%20Canone%20alla%20Seconda.flac"),
        Track(8, "Variation 7", "2:12", 36801942L, "32b080699983187f5961bc417e2efe7f39cee1eb",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2008%20Variatio%207%20a%201%20ovvero%202%20Clav..flac"),
        Track(9, "Variation 8", "1:57", 34199720L, "6690fac60330655c0e7a6f6317191ecb385adf88",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2009%20Variatio%208%20a%202%20Clav..flac"),
        Track(10, "Variation 9", "2:06", 35239344L, "c2ac7994f1d78f0a798bd4664aca7c43b7315ae2",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2010%20Variatio%209%20a%201%20Clav.%20Canone%20alla%20Terza.flac"),
        Track(11, "Variation 10", "1:46", 30416759L, "e49c785602eda40774c478b2869a052f081ecc7a",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2011%20Variatio%2010%20a%201%20Clav.%20Fughetta.flac"),
        Track(12, "Variation 11", "2:09", 37066201L, "5b697e52fb75af64b084144b5bcfd4537488ba1e",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2012%20Variatio%2011%20a%202%20Clav..flac"),
        Track(13, "Variation 12", "2:16", 39284321L, "01e248a2e9a6acc20fc9c7429b58d4357a4cf5d6",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2013%20Variatio%2012%20Canone%20alla%20Quarta.flac"),
        Track(14, "Variation 13", "4:14", 70415211L, "3cd07c6ee519c7de480a7c7ae2fc4fd61068abd7",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2014%20Variatio%2013%20a%202%20Clav..flac"),
        Track(15, "Variation 14", "2:17", 39531592L, "7e6f310b3fdbfaf59c4749345d2c3670eb3d0d15",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2015%20Variatio%2014%20a%202%20Clav..flac"),
        Track(16, "Variation 15", "4:33", 75384629L, "bcda9913dd4fd65206f0327f1f072627f6443b0b",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-16Variatio15A1Clav.CanoneAllaQuinta.flac"),
        Track(17, "Variation 16", "3:09", 54540343L, "fc30a556f19a1b45d446777cfc5b2b97240b879b",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-17Variatio16A1Clav.Ouverture.flac"),
        Track(18, "Variation 17", "1:44", 30490578L, "71f5059bcd6013411e37a4d79228c256db8a37dd",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-18Variatio17A2Clav..flac"),
        Track(19, "Variation 18", "1:49", 30063505L, "b35674e987d023d079a4ac939c2aa3f3a48cb0d0",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-19Variatio18A1Clav.CanoneAllaSexta.flac"),
        Track(20, "Variation 19", "1:25", 23902308L, "4b5150c948904af6e07ac3ee54780dd8479447f6",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-20Variatio19A1Clav..flac"),
        Track(21, "Variation 20", "2:05", 36392512L, "9a63175f456d759fe2eea23ffa5368b916c318c8",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-21Variatio20A2Clav..flac"),
        Track(22, "Variation 21", "3:55", 64942687L, "4d2ca23bae9239223301243846ade5ac5792459a",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-22Variatio21CanoneAllaSettima.flac"),
        Track(23, "Variation 22", "1:33", 26209950L, "2d15690f4574562a90c15315a5d8e7c023dfca7b",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-23Variatio22A1Clav..flac"),
        Track(24, "Variation 23", "2:20", 40450597L, "fd2b3bfa603eb91079f61e96b4802c0db7e9e5c1",
            "Kimiko%20Ishizaka%20-%20J.S.%20Bach-%20-Open-%20Goldberg%20Variations%2C%20BWV%20988%20%28Piano%29%20-%2024%20Variatio%2023%20a%202%20Clav..flac"),
        Track(25, "Variation 24", "2:45", 46714544L, "2c9bae25779529c24700c195c47a6c22d58b0651",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-25Variatio24A1Clav.CanoneAllOttava.flac"),
        Track(26, "Variation 25", "9:18", 150684005L, "cfd8fbcdf650aa25005422e3f53b812c2600605a",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-26Variatio25A2Clav..flac"),
        Track(27, "Variation 26", "2:03", 35435803L, "f6971c83800264294ffff6844f0c4f328367d100",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-27Variatio26A2Clav..flac"),
        Track(28, "Variations 27 & 28", "4:17", 73761883L, "06e85184ccf59f9e3c8df768c8700b0a91a62d72",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-28Variatio27A2Clav.CanoneAllaNona-Variatio28A2Clav..flac"),
        Track(29, "Variation 29", "2:09", 37375931L, "99b0830fdb5e1c46760f9ea558a977810b8385c7",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-29Variatio29A1Ovvero2Clav..flac"),
        Track(30, "Variation 30 · Quodlibet", "2:01", 34938564L, "20ecc931920e55464c870203910008808f7f104b",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-30Variatio30A1Clav.Quodlibet.flac"),
        Track(31, "Aria da capo", "2:50", 45769821L, "f950b389adaa8fab4603be23ae7943c4b4ce96be",
            "KimikoIshizaka-J.s.Bach--open-GoldbergVariationsBwv988piano-31AriaDaCapoEFine.flac"),
    )
    private val lookup = tracks.associateBy { it.song.videoId }
    fun track(id: String): Track? = lookup[id]
}
