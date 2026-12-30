package io.nova.music;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.os.Handler;
import android.os.Looper;
import android.widget.RemoteViews;
import androidx.core.content.ContextCompat;
import androidx.media3.common.Player;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;

/** Each control targets Nova's session, never whichever app happens to have focus. */
public abstract class NovaWidget extends AppWidgetProvider {
    public static final class Square extends NovaWidget {}
    public static final class Wide extends NovaWidget {}
    public static final class Pill extends NovaWidget {}
    static final String TOGGLE = "nova.toggle", PREVIOUS = "nova.prev", NEXT = "nova.next";

    @Override public void onReceive(Context context, Intent intent) {
        String action = intent.getAction();
        if (TOGGLE.equals(action) || PREVIOUS.equals(action) || NEXT.equals(action)) {
            PendingResult token = goAsync();
            control(context, action, token::finish);
        } else super.onReceive(context, intent);
    }

    static void control(Context context, String action, Runnable finish) {
        Context app = context.getApplicationContext();
        SessionToken token = new SessionToken(app, new ComponentName(app, PlaybackService.class));
        var connection = new MediaController.Builder(app, token).buildAsync();
        Handler main = new Handler(Looper.getMainLooper());
        boolean[] released = {false};
        Runnable release = () -> {
            if (released[0]) return;
            released[0] = true;
            MediaController.releaseFuture(connection);
            finish.run();
        };
        main.postDelayed(release, 6000);
        connection.addListener(() -> {
            if (released[0]) return;
            try {
                MediaController controller = connection.get();
                if (PREVIOUS.equals(action)) controller.seekToPrevious();
                else if (NEXT.equals(action)) controller.seekToNext();
                else if (controller.getPlayWhenReady() && controller.getPlaybackState() != Player.STATE_ENDED)
                    controller.pause();
                else {
                    if (controller.getPlaybackState() == Player.STATE_ENDED) controller.seekToDefaultPosition();
                    controller.play();
                }
            } catch (Exception ignored) {
                // Service unavailable. The widget label always opens Nova.
            }
            main.removeCallbacks(release);
            main.postDelayed(release, 700);
        }, ContextCompat.getMainExecutor(app));
    }

    @Override public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        refresh(context, PlaybackService.current());
    }

    static void refresh(Context context, Player player) {
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        if (manager == null) return;
        render(context, manager, Square.class, R.layout.widget_square, player);
        render(context, manager, Wide.class, R.layout.widget_wide, player);
        render(context, manager, Pill.class, R.layout.widget_pill, player);
    }

    private static void render(Context context, AppWidgetManager manager, Class<?> widget, int layout, Player player) {
        int[] ids = manager.getAppWidgetIds(new ComponentName(context, widget));
        if (ids == null || ids.length == 0) return;
        RemoteViews views = new RemoteViews(context.getPackageName(), layout);
        boolean playing = player != null && player.getPlayWhenReady()
                && player.getPlaybackState() != Player.STATE_ENDED;
        if (player != null && player.getCurrentMediaItem() != null) {
            views.setTextViewText(R.id.title, player.getMediaMetadata().title);
            views.setTextViewText(R.id.artist, player.getMediaMetadata().artist);
        }
        views.setImageViewResource(R.id.play, playing ? R.drawable.ic_pause : R.drawable.ic_play);
        views.setContentDescription(R.id.play, playing ? "Pause" : "Play");
        PendingIntent launch = PendingIntent.getActivity(context, 0, new Intent(context, MainActivity.class),
                PendingIntent.FLAG_IMMUTABLE);
        views.setOnClickPendingIntent(R.id.widget, launch);
        views.setOnClickPendingIntent(R.id.play, action(context, widget, TOGGLE));
        views.setOnClickPendingIntent(R.id.prev, action(context, widget, PREVIOUS));
        views.setOnClickPendingIntent(R.id.next, action(context, widget, NEXT));
        manager.updateAppWidget(ids, views);
    }

    private static PendingIntent action(Context context, Class<?> widget, String action) {
        return PendingIntent.getBroadcast(context, 0, new Intent(context, widget).setAction(action),
                PendingIntent.FLAG_IMMUTABLE);
    }
}
