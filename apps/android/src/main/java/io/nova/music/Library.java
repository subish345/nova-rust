package io.nova.music;

import android.content.Context;
import android.net.Uri;
import android.os.Process;
import androidx.media3.common.MediaItem;
import androidx.media3.common.MediaMetadata;
import androidx.media3.session.LibraryResult;
import androidx.media3.session.MediaLibraryService.LibraryParams;
import androidx.media3.session.MediaLibraryService.MediaLibrarySession;
import androidx.media3.session.MediaSession;
import androidx.media3.session.MediaSession.ControllerInfo;
import com.google.common.collect.ImmutableList;
import com.google.common.util.concurrent.Futures;
import com.google.common.util.concurrent.ListenableFuture;
import com.google.common.util.concurrent.ListeningExecutorService;
import com.google.common.util.concurrent.MoreExecutors;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Executors;

/** The car browser and external media controls only resolve known library IDs. */
@androidx.annotation.OptIn(markerClass = androidx.media3.common.util.UnstableApi.class)
final class Library implements MediaLibrarySession.Callback {
    private final Context context;
    private final ListeningExecutorService io = MoreExecutors.listeningDecorator(Executors.newSingleThreadExecutor());
    private static final MediaItem ROOT = folder("root", "Nova");
    private static final List<MediaItem> ROOT_ITEMS = Arrays.asList(
            folder("quick_picks", "Quick picks"), folder("recents", "Recently played"),
            folder("playlists", "Playlists"), folder("liked", "Liked songs"), folder("more", "All tracks"));

    Library(Context context) { this.context = context; }
    void close() { io.shutdownNow(); }

    @Override public MediaSession.ConnectionResult onConnect(MediaSession session, ControllerInfo info) {
        boolean privileged = info.getUid() > 0 && context.checkPermission(
                android.Manifest.permission.MEDIA_CONTENT_CONTROL, -1, info.getUid())
                == android.content.pm.PackageManager.PERMISSION_GRANTED;
        if (info.getUid() != Process.myUid() && !info.isTrusted() && !privileged) {
            return MediaSession.ConnectionResult.reject();
        }
        return MediaLibrarySession.Callback.super.onConnect(session, info);
    }

    private static MediaItem folder(String id, String title) {
        return new MediaItem.Builder().setMediaId(id).setMediaMetadata(new MediaMetadata.Builder()
                .setTitle(title).setIsPlayable(false).setIsBrowsable(true)
                .setMediaType(MediaMetadata.MEDIA_TYPE_FOLDER_MIXED).build()).build();
    }

    static MediaItem song(JSONObject track) throws Exception {
        String src = track.getString("src");
        Uri uri = Uri.parse(src);
        if (src.matches("/?demo/[a-zA-Z0-9_.-]+")) {
            uri = Uri.parse("asset:///" + src.replaceFirst("^/", ""));
        } else if (!("content".equals(uri.getScheme()) ||
                ("https".equals(uri.getScheme()) && uri.getHost() != null && uri.getUserInfo() == null))) {
            throw new IllegalArgumentException("Invalid source");
        }
        MediaMetadata.Builder metadata = new MediaMetadata.Builder()
                .setTitle(track.optString("title")).setArtist(track.optString("artist"))
                .setAlbumTitle(track.optString("album")).setIsPlayable(true).setIsBrowsable(false)
                .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC);
        String art = track.optString("art");
        if (art.matches("/?demo/[a-zA-Z0-9_.-]+")) {
            metadata.setArtworkUri(Uri.parse("asset:///" + art.replaceFirst("^/", "")));
        } else if (art.startsWith("data:image/jpeg;base64,") && art.length() < 125000) {
            try {
                metadata.setArtworkData(android.util.Base64.decode(art.substring(23), android.util.Base64.DEFAULT),
                        MediaMetadata.PICTURE_TYPE_FRONT_COVER);
            } catch (IllegalArgumentException ignored) { }
        }
        return new MediaItem.Builder().setMediaId(track.getString("id")).setUri(uri).setTag(src)
                .setMediaMetadata(metadata.build()).build();
    }

    /** Voice requests resolve only to already-saved local library items. */
    static JSONObject search(Context context, String query) throws Exception {
        String saved = Vault.load(context);
        if (saved == null) return null;
        JSONArray tracks = new JSONObject(saved).getJSONArray("tracks");
        JSONObject request = new JSONObject().put("tracks", tracks)
                .put("query", query == null ? "" : query.trim());
        JSONObject response = new JSONObject(Native.dispatch(request.toString()));
        String first = response.getJSONArray("results").optString(0);
        for (int i = 0; i < tracks.length(); i++) {
            JSONObject track = tracks.getJSONObject(i);
            if (first.equals(track.optString("id"))) return track;
        }
        return null;
    }

    private static final class Index {
        final Map<String, MediaItem> tracks = new LinkedHashMap<>();
        final JSONObject state;
        final JSONArray playlists;
        final long positionMs;

        Index(Context context) throws Exception {
            String json = Vault.load(context);
            JSONObject data = json == null ? new JSONObject() : new JSONObject(json);
            state = data.optJSONObject("state") != null ? data.getJSONObject("state") : new JSONObject();
            positionMs = Math.max(0, Math.round(data.optDouble("position", 0) * 1000));
            playlists = state.optJSONArray("playlists") == null ? new JSONArray() : state.getJSONArray("playlists");
            JSONArray all = data.optJSONArray("tracks");
            if (all != null) for (int i = 0; i < all.length(); i++) {
                try {
                    MediaItem item = song(all.getJSONObject(i));
                    tracks.put(item.mediaId, item);
                } catch (Exception ignored) { }
            }
        }

        List<MediaItem> children(String parent) {
            if ("root".equals(parent)) return ROOT_ITEMS;
            if ("more".equals(parent)) return new ArrayList<>(tracks.values());
            List<MediaItem> result = new ArrayList<>();
            JSONArray ids = null;
            if ("liked".equals(parent)) ids = state.optJSONArray("likes");
            else if ("recents".equals(parent)) ids = state.optJSONArray("history");
            else if ("quick_picks".equals(parent)) {
                JSONArray queue = state.optJSONArray("queue");
                if (queue != null) for (int i = Math.max(0, state.optInt("index")); i < queue.length(); i++) {
                    JSONObject item = queue.optJSONObject(i);
                    if (item != null) {
                        MediaItem song = tracks.get(item.optString("id"));
                        if (song != null) result.add(song);
                    }
                    if (result.size() >= 12) break;
                }
                if (result.isEmpty()) {
                    for (MediaItem song : tracks.values()) {
                        result.add(song);
                        if (result.size() >= 12) break;
                    }
                }
            } else {
                for (int i = 0; i < playlists.length(); i++) {
                    JSONObject playlist = playlists.optJSONObject(i);
                    if (playlist == null) continue;
                    String id = "list/" + playlist.optString("id");
                    if ("playlists".equals(parent)) result.add(folder(id, playlist.optString("name")));
                    if (parent.equals(id)) ids = playlist.optJSONArray("tracks");
                }
            }
            if (ids != null) for (int i = 0; i < ids.length(); i++) {
                MediaItem song = tracks.get(ids.optString(i));
                if (song != null) result.add(song);
            }
            return result;
        }
    }

    @Override public ListenableFuture<MediaSession.MediaItemsWithStartPosition> onPlaybackResumption(
            MediaSession session, ControllerInfo controller, boolean isForPlayback) {
        return io.submit(() -> {
            Index index = new Index(context);
            List<MediaItem> items = new ArrayList<>();
            JSONArray queue = index.state.optJSONArray("queue");
            int start = 0;
            if (queue != null) {
                for (int i = 0; i < queue.length(); i++) {
                    JSONObject entry = queue.optJSONObject(i);
                    if (entry == null) continue;
                    MediaItem item = index.tracks.get(entry.optString("id"));
                    if (item == null) continue;
                    if (i == index.state.optInt("index")) start = items.size();
                    items.add(item);
                }
            }
            if (items.isEmpty()) items.addAll(index.children("quick_picks"));
            if (items.isEmpty()) throw new IllegalStateException("No saved tracks");
            return new MediaSession.MediaItemsWithStartPosition(items, start, index.positionMs);
        });
    }

    @Override public ListenableFuture<LibraryResult<MediaItem>> onGetLibraryRoot(
            MediaLibrarySession session, ControllerInfo browser, LibraryParams params) {
        return Futures.immediateFuture(LibraryResult.ofItem(ROOT, params));
    }

    @Override public ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> onGetChildren(
            MediaLibrarySession session, ControllerInfo browser, String parent, int page, int size, LibraryParams params) {
        return io.submit(() -> {
            try {
                List<MediaItem> list = "root".equals(parent) ? ROOT_ITEMS : new Index(context).children(parent);
                int start = (int) Math.min((long) Math.max(0, page) * Math.max(0, size), list.size());
                int end = (int) Math.min((long) start + Math.max(size, 0), list.size());
                return LibraryResult.ofItemList(list.subList(start, end), params);
            } catch (Exception e) {
                return LibraryResult.ofError(androidx.media3.session.SessionError.ERROR_IO);
            }
        });
    }

    @Override public ListenableFuture<LibraryResult<MediaItem>> onGetItem(
            MediaLibrarySession session, ControllerInfo browser, String id) {
        return io.submit(() -> {
            if ("root".equals(id)) return LibraryResult.ofItem(ROOT, null);
            for (MediaItem item : ROOT_ITEMS) if (id.equals(item.mediaId)) return LibraryResult.ofItem(item, null);
            Index index = new Index(context);
            MediaItem song = index.tracks.get(id);
            if (song != null) return LibraryResult.ofItem(song, null);
            for (MediaItem item : index.children("playlists")) {
                if (id.equals(item.mediaId)) return LibraryResult.ofItem(item, null);
            }
            return LibraryResult.ofError(androidx.media3.session.SessionError.ERROR_BAD_VALUE);
        });
    }

    @Override public ListenableFuture<List<MediaItem>> onAddMediaItems(
            MediaSession session, ControllerInfo controller, List<MediaItem> items) {
        return io.submit(() -> {
            Index index = new Index(context);
            List<MediaItem> result = new ArrayList<>();
            for (MediaItem item : items) {
                String id = item.mediaId;
                if (item.requestMetadata.searchQuery != null) {
                    JSONObject found = search(context, item.requestMetadata.searchQuery);
                    if (found == null) continue;
                    id = found.getString("id");
                }
                MediaItem song = index.tracks.get(id);
                if (song != null) result.add(song);
            }
            return result;
        });
    }
}
