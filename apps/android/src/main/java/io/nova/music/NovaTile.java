package io.nova.music;

import android.service.quicksettings.Tile;
import android.service.quicksettings.TileService;
import androidx.media3.common.Player;

/** Bind UI only while Quick Settings is visible. */
public final class NovaTile extends TileService implements Player.Listener {
    private Player observed;
    private boolean listening;

    @Override public void onStartListening() {
        super.onStartListening();
        listening = true;
        connect();
    }

    private void connect() {
        if (!listening) return;
        if (observed != null) observed.removeListener(this);
        observed = PlaybackService.current();
        if (observed != null) observed.addListener(this);
        update();
    }

    @Override public void onStopListening() {
        if (observed != null) observed.removeListener(this);
        listening = false;
        observed = null;
        super.onStopListening();
    }

    @Override public void onClick() {
        super.onClick();
        NovaWidget.control(this, NovaWidget.TOGGLE, this::connect);
    }

    @Override public void onEvents(Player player, Player.Events events) { update(); }

    private void update() {
        Tile tile = getQsTile();
        if (tile == null) return;
        boolean playing = observed != null && observed.isPlaying();
        tile.setState(playing ? Tile.STATE_ACTIVE : Tile.STATE_INACTIVE);
        tile.setLabel("Nova");
        tile.setContentDescription(playing ? "Pause Nova" : "Play Nova");
        if (android.os.Build.VERSION.SDK_INT >= 29)
            tile.setSubtitle(playing ? "Playing" : "Play");
        tile.updateTile();
    }
}
