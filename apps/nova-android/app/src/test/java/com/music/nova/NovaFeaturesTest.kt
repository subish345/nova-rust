package com.music.nova

import com.music.nova.data.listentogether.JamInviteLink
import com.music.nova.data.listentogether.ParsedJamInvite
import com.music.nova.data.listentogether.WifiHost
import com.music.nova.data.settings.AutomixPerformanceMode
import com.music.nova.data.settings.PerformancePolicy
import com.music.nova.data.settings.PerformanceProfile
import com.music.nova.data.settings.policy
import com.music.nova.download.OpenGoldberg
import org.junit.Assert.*
import org.junit.Test
import java.net.URI
import java.net.URLEncoder

class NovaFeaturesTest {
    private val pin = "1a".repeat(32)
    private val base = "https://192.168.1.14:43420/nova-wifi/30903/$pin"
    private val saved = PerformancePolicy(false, false, false, AutomixPerformanceMode.BALANCED)

    @Test fun privateBuildDoesNotRegisterDiscordOrHandleOtherAppsInvitations() {
        assertTrue(com.music.nova.data.discord.DiscordApplication.ID.isEmpty())
        assertFalse(com.music.nova.data.discord.DiscordApplication.enabled)
        assertEquals("nova://party/ABC123", JamInviteLink.schemeUrl("abc123"))
        assertNull(JamInviteLink.parseInvite("nikomusic://party/ABC123", ""))
    }

    @Test fun wifiLinksCarryTheRoomAndCertificate() {
        val link = JamInviteLink.url("abC123", base, "")
        assertEquals("http://192.168.1.14:30903/invite/ABC123#43420.$pin", link)
        assertEquals(ParsedJamInvite("ABC123", base), JamInviteLink.parseSharedLink(link, ""))
        val deep = "nova://party/ABC123?server=" + URLEncoder.encode(base, "UTF-8")
        assertEquals(ParsedJamInvite("ABC123", base), JamInviteLink.parseInvite(deep, ""))
        assertEquals(base, WifiHost.endpoint("$base/ws/parties/ABC123")?.base)
    }
    @Test fun untrustedHostsAndMalformedLinksAreRejected() {
        val link = JamInviteLink.url("ABC123", base, "")
        for (bad in listOf(link.dropLast(1), link.replace("192.168.1.14", "8.8.8.8"),
            link.replace("192.168.1.14", "10.0.0.256"), link.replace("43420", "65536"),
            "nova://party/ABC-123", "nova://party/ABC123?server=ftp://example.com",
            "https://a@b.com/invite/ABC123", "https://b.com/../invite/ABC123",
            "https://b.com/invite/ABC123#other")) assertNull(bad, JamInviteLink.parseSharedLink(bad, ""))
    }
    @Test fun customHttpsLinksRequireExplicitPaste() {
        val link = "https://example.org/app/invite/abc123"
        assertNull(JamInviteLink.parseInvite(link, ""))
        assertEquals(ParsedJamInvite("ABC123", "https://example.org/app"), JamInviteLink.parseSharedLink(link, ""))
    }
    @Test fun openGoldbergFilesAreUniqueAndBoundToTheArchive() {
        val tracks = OpenGoldberg.tracks
        assertEquals(31, tracks.size)
        assertEquals(31, tracks.map { it.url }.distinct().size)
        for (track in tracks) {
            assertSame(track, OpenGoldberg.track(track.song.videoId))
            val uri = URI(track.url)
            assertEquals("https", uri.scheme)
            assertEquals("archive.org", uri.host)
            assertTrue(uri.path.startsWith("/download/OpenGoldbergVariations/"))
            assertTrue(uri.path.endsWith(".flac"))
            assertTrue(track.size > 0)
            assertTrue(track.checksum.matches(Regex("[a-f0-9]{40}")))
            assertEquals("audio/flac", track.route().mimeType)
            assertFalse(track.route().taggable)
        }
        assertNull(OpenGoldberg.track("nova:goldberg:unknown"))
    }
    @Test fun systemPolicyRespondsToPowerAndMotionAndRestoresPersonalChoices() {
        assertEquals(saved, PerformanceProfile.SYSTEM.policy(saved, false, false))
        assertEquals(saved.copy(lessMotion = true), PerformanceProfile.SYSTEM.policy(saved, false, true))
        val light = PerformanceProfile.LIGHT.policy(saved, false, false)
        assertEquals(PerformancePolicy(true, true, true, AutomixPerformanceMode.EFFICIENT), light)
        assertEquals(light, PerformanceProfile.SYSTEM.policy(saved, true, false))
        assertEquals(light, PerformanceProfile.SYSTEM.policy(light, false, false))
    }
    @Test fun highPerformanceHonoursDisabledMotion() {
        val high = PerformanceProfile.HIGH.policy(saved, false, true)
        assertTrue(high.lessMotion)
        assertFalse(high.lessBlur)
        assertEquals(AutomixPerformanceMode.PERFORMANCE, high.analysis)
    }
}
