package io.nova.music;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import android.content.ComponentName;
import android.content.Context;
import android.os.Looper;
import android.os.SystemClock;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;

import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.function.Predicate;

/** Exercises the same service commands as the WebView, without networking or user files. */
@RunWith(AndroidJUnit4.class)
public final class NovaPlaybackTest {
    private static JSONObject command(String op, JSONObject data) throws Exception {
        FutureTask<Object> task = new FutureTask<>(() -> PlaybackService.command(op, data));
        InstrumentationRegistry.getInstrumentation().runOnMainSync(task);
        return (JSONObject) task.get(3, TimeUnit.SECONDS);
    }

    private static JSONObject await(Predicate<JSONObject> predicate) throws Exception {
        long deadline = SystemClock.elapsedRealtime() + 6000;
        JSONObject status;
        do {
            status = command("status", new JSONObject());
            if (status.has("error")) throw new AssertionError(status.getString("error"));
            if (predicate.test(status)) return status;
            SystemClock.sleep(50);
        } while (SystemClock.elapsedRealtime() < deadline);
        throw new AssertionError("Unexpected player state " + status);
    }

    @Test public void playSeekTransitionAndSleep() throws Exception {
        Context app = InstrumentationRegistry.getInstrumentation().getTargetContext();
        var instrument = InstrumentationRegistry.getInstrumentation();
        // Start playback under the same foreground audio-focus rules as a user tap.
        var activity = instrument.startActivitySync(new android.content.Intent(app, MainActivity.class)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK));
        instrument.waitForIdleSync();
        SessionToken token = new SessionToken(app, new ComponentName(app, PlaybackService.class));
        var future = new MediaController.Builder(app, token)
                .setApplicationLooper(Looper.getMainLooper()).buildAsync();
        MediaController controller = future.get(10, TimeUnit.SECONDS);
        try {
            JSONArray songs = new JSONArray();
            for (int i = 1; i <= 2; i++) {
                songs.put(new JSONObject().put("id", "nova-" + i).put("src", "demo/" + i + ".mp3"));
            }
            command("volume", new JSONObject().put("value", 0));
            command("play", new JSONObject().put("tracks", songs).put("index", 0).put("playing", false));
            JSONObject first = await(s -> s.optDouble("duration") > 5);
            assertEquals("demo/1.mp3", first.getString("src"));
            command("speed", new JSONObject().put("value", 1.25));
            command("seek", new JSONObject().put("position", first.getDouble("duration") - 1.0));
            command("resume", new JSONObject());
            JSONObject next = await(s -> s.optInt("index") == 1 && s.optDouble("position") > 0.05);
            assertEquals("demo/2.mp3", next.getString("src"));
            assertTrue(next.getBoolean("playing"));
            command("timer", new JSONObject().put("seconds", 0.25));
            await(s -> !s.optBoolean("playing") && s.optDouble("timer") == 0);
        } finally {
            command("play", new JSONObject().put("tracks", new JSONArray()));
            instrument.runOnMainSync(controller::release);
            instrument.runOnMainSync(activity::finish);
        }
    }
}
