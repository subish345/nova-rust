package io.nova.music;

import android.app.PendingIntent;
import android.content.Intent;
import android.media.audiofx.Equalizer;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import androidx.media3.common.AudioAttributes;
import androidx.media3.common.C;
import androidx.media3.common.MediaItem;
import androidx.media3.common.Player;
import androidx.media3.datasource.DefaultDataSource;
import androidx.media3.datasource.okhttp.OkHttpDataSource;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.session.MediaLibraryService;
import androidx.media3.session.MediaSession;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.List;

/** Service owns the decoder, audio focus and timers even while the Activity is stopped. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
public final class PlaybackService extends MediaLibraryService {
    static final String AGENT = "NovaMusic/0.4.2 (https://github.com/subish345/nova-rust)";
    private static PlaybackService active;
    static Player current() { return active != null ? active.player : null; }
    private ExoPlayer player;
    private int wifiRate, mobileRate;
    private android.net.ConnectivityManager network;
    private final android.net.ConnectivityManager.NetworkCallback changes = new android.net.ConnectivityManager.NetworkCallback() {
        @Override public void onCapabilitiesChanged(android.net.Network n, android.net.NetworkCapabilities caps) {
            handler.post(() -> { if (active == PlaybackService.this) applyQuality(); });
        }
    };
    private void applyQuality() {
        android.net.NetworkCapabilities caps = network.getNetworkCapabilities(network.getActiveNetwork());
        int rate = caps != null && caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) ? wifiRate : mobileRate;
        player.setTrackSelectionParameters(player.getTrackSelectionParameters().buildUpon()
                .setMaxAudioBitrate(rate > 0 ? rate : Integer.MAX_VALUE).build());
    }
    private Library library;
    private MediaLibrarySession session;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Equalizer equalizer;
    private final double[] gains = new double[5];
    private long deadline;
    private boolean timerFade;
    private float userVolume = 1f;
    private final Runnable fadeTick = this::applyVolume;
    private void applyVolume() {
        handler.removeCallbacks(fadeTick);
        long remaining = deadline - SystemClock.elapsedRealtime();
        float scale = 1f;
        if (timerFade && deadline > 0) {
            scale = Math.min(1f, Math.max(0f, remaining / 10000f));
            if (remaining > 0) handler.postDelayed(fadeTick, Math.max(100, remaining - 10000));
        }
        player.setVolume(userVolume * scale);
    }

    private final Runnable stopTimer = () -> {
        deadline = 0;
        player.pause();
        applyVolume();
    };

    @Override public void onCreate() {
        super.onCreate();
        OkHttpDataSource.Factory http = new OkHttpDataSource.Factory(LibraryTransport.factory()).setUserAgent(AGENT);
        DefaultDataSource.Factory data = new DefaultDataSource.Factory(this, http);
        player = new ExoPlayer.Builder(this)
                .setMediaSourceFactory(new DefaultMediaSourceFactory(data))
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).setUsage(C.USAGE_MEDIA).build(), true)
                .setHandleAudioBecomingNoisy(true).setWakeMode(C.WAKE_MODE_LOCAL).build();
        library = new Library(this);
        Intent intent = new Intent(this, MainActivity.class);
        PendingIntent open = PendingIntent.getActivity(this, 0, intent, PendingIntent.FLAG_IMMUTABLE);
        session = new MediaLibrarySession.Builder(this, player, library).setSessionActivity(open).build();
        player.addListener(new Player.Listener() {
            @Override public void onEvents(Player current, Player.Events events) {
                if (events.containsAny(Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_PLAY_WHEN_READY_CHANGED,
                        Player.EVENT_PLAYBACK_STATE_CHANGED, Player.EVENT_MEDIA_METADATA_CHANGED))
                    NovaWidget.refresh(PlaybackService.this, current);
            }

            @Override public void onAudioSessionIdChanged(int id) {
                releaseEqualizer();
                applyEqualizer();
            }

            @Override public void onPlayWhenReadyChanged(boolean ready, int reason) {
                if (!ready && reason == Player.PLAY_WHEN_READY_CHANGE_REASON_END_OF_MEDIA_ITEM) {
                    player.setPauseAtEndOfMediaItems(false);
                }
            }
        });
        active = this;
        network = getSystemService(android.net.ConnectivityManager.class);
        network.registerDefaultNetworkCallback(changes);
    }

    @Override public MediaLibrarySession onGetSession(MediaSession.ControllerInfo controller) {
        return session;
    }

    @Override public void onTaskRemoved(Intent rootIntent) {
        if (getSharedPreferences("preferences", MODE_PRIVATE).getBoolean("stopRemoved", false)) {
            player.pause();
            player.stop();
            stopSelf();
        } else {
            super.onTaskRemoved(rootIntent);
        }
    }

    @Override public void onDestroy() {
        active = null;
        network.unregisterNetworkCallback(changes);
        NovaWidget.refresh(this, null);
        handler.removeCallbacksAndMessages(null);
        releaseEqualizer();
        session.release();
        player.release();
        library.close();
        super.onDestroy();
    }

    private void releaseEqualizer() {
        if (equalizer != null) {
            equalizer.release();
            equalizer = null;
        }
    }

    private boolean applyEqualizer() {
        boolean enabled = false;
        for (double db : gains) enabled |= Math.abs(db) > 0.01;
        if (!enabled) {
            releaseEqualizer();
            return true;
        }
        int sessionId = player.getAudioSessionId();
        if (sessionId <= 0 || player.getPlaybackState() == Player.STATE_IDLE) return true;
        try {
            if (equalizer == null) equalizer = new Equalizer(0, sessionId);
            short count = equalizer.getNumberOfBands();
            short[] range = equalizer.getBandLevelRange();
            for (short i = 0; i < count; i++) {
                double position = i * 4.0 / Math.max(1, count - 1);
                int left = (int) position;
                double db = gains[left] + (position - left) * (gains[Math.min(4, left + 1)] - gains[left]);
                equalizer.setBandLevel(i, (short) Math.max(range[0], Math.min(range[1], Math.round(db * 100))));
            }
            return equalizer.setEnabled(true) == 0;
        } catch (RuntimeException unavailable) {
            releaseEqualizer();
            return false;
        }
    }

    private JSONObject status() throws Exception {
        long length = player.getDuration();
        boolean ended = player.getPlaybackState() == Player.STATE_ENDED;
        MediaItem track = player.getCurrentMediaItem();
        JSONObject result = new JSONObject()
                .put("index", track == null ? -1 : player.getCurrentMediaItemIndex())
                .put("position", Math.max(0, player.getCurrentPosition()) / 1000.0)
                .put("duration", length == C.TIME_UNSET ? 0 : length / 1000.0)
                .put("playing", player.getPlayWhenReady() && !ended && player.getPlayerError() == null)
                .put("ended", ended)
                .put("timer", player.getPauseAtEndOfMediaItems() ? -1 :
                        Math.max(0, deadline - SystemClock.elapsedRealtime()) / 1000.0);
        androidx.media3.common.Format format = player.getAudioFormat();
        if (format != null && format.sampleRate > 0 && format.channelCount > 0) {
            result.put("rate", format.sampleRate).put("channels", format.channelCount);
        }
        if(format!=null){
            result.put("decoder",format.sampleMimeType);
            if(format.bitrate>0)result.put("bitrate",format.bitrate);
        }
        result.put("skipSilence",player.getSkipSilenceEnabled());
        if (track != null && track.localConfiguration != null) result.put("src", track.localConfiguration.tag);
        if (player.getPlayerError() != null) result.put("error", player.getPlayerError().getErrorCodeName());
        return result;
    }

    private void commandPlay(JSONObject request) throws Exception {
        JSONArray tracks = request.getJSONArray("tracks");
        List<MediaItem> list = new ArrayList<>();
        for (int i = 0; i < tracks.length(); i++) list.add(Library.song(tracks.getJSONObject(i)));
        if (list.isEmpty()) {
            player.stop();
            player.clearMediaItems();
            return;
        }
        int index = Math.max(0, Math.min(request.optInt("index"), list.size() - 1));
        long position = milliseconds(request.optDouble("position", 0));
        MediaItem current = player.getCurrentMediaItem();
        if (current != null && current.mediaId.equals(list.get(index).mediaId)
                && player.getPlaybackState() == Player.STATE_READY
                && Math.abs(position - player.getCurrentPosition()) < 600) {
            // Keep the active decoder and output buffer when the user edits the queue.
            int old = player.getCurrentMediaItemIndex();
            player.replaceMediaItems(old + 1, player.getMediaItemCount(), list.subList(index + 1, list.size()));
            player.replaceMediaItems(0, old, list.subList(0, index));
        } else {
            player.setMediaItems(list, index, position);
            player.prepare();
        }
        player.setPlayWhenReady(request.optBoolean("playing", true));
        applyEqualizer();
    }

    private static long milliseconds(double seconds) {
        return Math.max(0, Math.round(seconds * 1000));
    }

    private Object run(String op, JSONObject request) throws Exception {
        switch (op) {
            case "status" -> { return status(); }
            case "play" -> commandPlay(request);
            case "pause" -> player.pause();
            case "resume" -> {
                if (player.getPlaybackState() == Player.STATE_ENDED) player.seekTo(0);
                if (player.getPlaybackState() == Player.STATE_IDLE) player.prepare();
                player.play();
            }
            case "seek" -> player.seekTo(milliseconds(request.getDouble("position")));
            case "volume" -> {
                userVolume = (float) Math.max(0, Math.min(1, request.getDouble("value")));
                applyVolume();
            }
            case "quality" -> {
                wifiRate = request.optInt("wifi");
                mobileRate = request.optInt("mobile");
                applyQuality();
            }
            case "timerFade" -> {
                timerFade = request.getBoolean("value");
                applyVolume();
            }
            case "speed" -> player.setPlaybackSpeed((float) Math.max(.5, Math.min(2, request.getDouble("value"))));
            case "skipSilence" -> player.setSkipSilenceEnabled(request.getBoolean("value"));
            case "repeat" -> player.setRepeatMode(switch (request.getString("mode")) {
                case "one" -> Player.REPEAT_MODE_ONE;
                case "all" -> Player.REPEAT_MODE_ALL;
                default -> Player.REPEAT_MODE_OFF;
            });
            case "eq" -> {
                JSONArray levels = request.getJSONArray("gains");
                for (int i = 0; i < 5; i++) gains[i] = levels.optDouble(i, 0);
                if (!applyEqualizer()) throw new UnsupportedOperationException("Equalizer unavailable");
            }
            case "timer" -> {
                handler.removeCallbacks(stopTimer);
                double seconds = request.getDouble("seconds");
                player.setPauseAtEndOfMediaItems(seconds < 0);
                long delay = milliseconds(Math.min(seconds, 86400));
                deadline = delay > 0 ? SystemClock.elapsedRealtime() + delay : 0;
                if (delay > 0) handler.postDelayed(stopTimer, delay);
                applyVolume();
            }
            default -> throw new IllegalArgumentException("Unknown playback command");
        }
        return null;
    }

    // Same-process entry point, gated by the Activity's connected MediaController.
    static Object command(String op, JSONObject request) throws Exception {
        if (active == null || Looper.myLooper() != Looper.getMainLooper()) throw new IllegalStateException();
        return active.run(op, request);
    }
}
