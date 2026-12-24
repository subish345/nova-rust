package io.nova.music;

import android.content.ComponentName;
import android.content.Context;
import android.net.Uri;
import android.os.Looper;
import androidx.media3.common.MediaItem;
import androidx.media3.session.MediaBrowser;
import androidx.media3.session.SessionToken;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.google.common.util.concurrent.ListenableFuture;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.util.Arrays;
import java.util.concurrent.TimeUnit;

import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public final class NovaBrowserTest {
    private final Context app = InstrumentationRegistry.getInstrumentation().getTargetContext();

    @Test public void onlineBridge() throws Exception {
        JSONObject status = new JSONObject(Native.online("{\"method\":\"status\"}"));
        assertFalse(status.getBoolean("spotify"));
        assertFalse(status.getBoolean("youtube"));
        JSONObject link = new JSONObject(Native.online(new JSONObject().put("method", "open")
                .put("provider", "youtube").put("q", "A & B").toString()));
        assertEquals("https://music.youtube.com/search?q=A+%26+B", link.getString("launch"));
        assertTrue(new JSONObject(Native.online("{\"method\":\"personal\",\"url\":\"http://invalid/\"}")).has("error"));
    }

    @Test public void autoBrowseRoot() throws Exception {
        assertEquals(BuildConfig.APPLICATION_ID, app.getPackageName());
        SessionToken token = new SessionToken(app, new ComponentName(app, PlaybackService.class));
        ListenableFuture<MediaBrowser> future = new MediaBrowser.Builder(app, token)
                .setApplicationLooper(Looper.getMainLooper()).buildAsync();
        MediaBrowser browser = future.get(10, TimeUnit.SECONDS);
        try {
            // Issue commands on the player looper. Resolve their futures on the test thread.
            var requestRoot = new java.util.concurrent.FutureTask<>(() -> browser.getLibraryRoot(null));
            InstrumentationRegistry.getInstrumentation().runOnMainSync(requestRoot);
            String id = requestRoot.get().get(5, TimeUnit.SECONDS).value.mediaId;
            assertEquals("root", id);
            var requestChildren = new java.util.concurrent.FutureTask<>(() -> browser.getChildren(id, 0, 10, null));
            InstrumentationRegistry.getInstrumentation().runOnMainSync(requestChildren);
            var items = requestChildren.get().get(5, TimeUnit.SECONDS).value;
            assertEquals(5, items.size());
            String[] expected = {"quick_picks", "recents", "playlists", "liked", "more"};
            for (int i = 0; i < expected.length; i++) {
                MediaItem item = items.get(i);
                assertEquals(expected[i], item.mediaId);
                assertEquals(Boolean.TRUE, item.mediaMetadata.isBrowsable);
            }
        } finally {
            InstrumentationRegistry.getInstrumentation().runOnMainSync(browser::release);
        }
    }

    @Test public void sourcePolicy() throws Exception {
        JSONObject track = new JSONObject().put("id", "demo").put("src", "demo/1.mp3");
        assertEquals(Uri.parse("asset:///demo/1.mp3"), Library.song(track).localConfiguration.uri);
        for (String blocked : Arrays.asList("file:///etc/path", "http://example.invalid/audio", "demo/../x")) {
            track.put("src", blocked);
            try {
                Library.song(track);
                fail("Source scheme policy");
            } catch (IllegalArgumentException expected) { }
        }
    }

    @Test public void sharedQueueUsesDistinctOccurrences() throws Exception {
        String command = "{\"tracks\":[{\"id\":\"a\"}],\"action\":{\"type\":\"play\",\"ids\":[\"a\",\"a\"]}}";
        var queue = new JSONObject(Native.dispatch(command)).getJSONObject("state").getJSONArray("queue");
        assertEquals(2, queue.length());
        assertNotEquals(queue.getJSONObject(0).getString("key"), queue.getJSONObject(1).getString("key"));
    }
}
