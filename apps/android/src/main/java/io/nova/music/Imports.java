package io.nova.music;

import android.content.ClipData;
import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.media.MediaMetadataRetriever;
import android.net.Uri;
import android.provider.MediaStore.Audio.Media;
import android.provider.OpenableColumns;
import android.util.LruCache;
import android.webkit.WebResourceResponse;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.Set;
import java.util.UUID;

/** Metadata and cover extraction run outside the UI and player threads. */
final class Imports {
    private final Context app;
    private final ContentResolver resolver;
    private static final String COVER = "https://appassets.androidplatform.net/cover/";
    private static final byte[] NO_COVER = new byte[0];
    // MediaStore assigns an album ID even when no image exists. Cache both
    // outcomes so queue edits do not reopen the same audio files repeatedly.
    private final LruCache<String, byte[]> covers = new LruCache<>(4 * 1024 * 1024) {
        @Override protected int sizeOf(String id, byte[] data) { return data.length + 128; }
    };

    Imports(Context context) {
        app = context.getApplicationContext();
        resolver = app.getContentResolver();
    }

    private static String or(String text, String alternative) {
        return (text == null || text.trim().isEmpty() || "<unknown>".equals(text)) ? alternative : text;
    }

    private static JSONObject track(Uri uri, String title, String artist, String album, long duration)
            throws Exception {
        String src = uri.toString();
        return new JSONObject()
                .put("id", UUID.nameUUIDFromBytes(src.getBytes(StandardCharsets.UTF_8)).toString())
                .put("src", src).put("title", or(title, "Untitled"))
                .put("artist", or(artist, "Unknown artist")).put("album", or(album, "Local files"))
                .put("duration", Math.max(0, duration) / 1000.0);
    }

    JSONArray scan() throws Exception {
        covers.evictAll();
        JSONArray songs = new JSONArray();
        String[] columns = {Media._ID, Media.TITLE, Media.ARTIST, Media.ALBUM, Media.DURATION, Media.ALBUM_ID};
        try (Cursor cursor = resolver.query(Media.EXTERNAL_CONTENT_URI, columns,
                Media.IS_MUSIC + "!=0", null, Media.TITLE + " COLLATE NOCASE ASC")) {
            if (cursor == null) throw new IllegalStateException();
            while (cursor.moveToNext()) {
                Uri uri = ContentUris.withAppendedId(Media.EXTERNAL_CONTENT_URI, cursor.getLong(0));
                JSONObject song = track(uri, cursor.getString(1), cursor.getString(2),
                        cursor.getString(3), cursor.getLong(4));
                if (cursor.getLong(5) > 0) song.put("art", COVER + cursor.getLong(0));
                songs.put(song);
            }
        }
        return songs;
    }

    // A numeric ID can only address an audio item in the granted MediaStore collection.
    WebResourceResponse cover(String id) {
        if (!id.matches("[0-9]{1,19}")) return noCover();
        byte[] jpeg = covers.get(id);
        if (jpeg == null) {
            jpeg = readCover(id);
            covers.put(id, jpeg);
        }
        return jpeg == NO_COVER ? noCover() :
                new WebResourceResponse("image/jpeg", null, new ByteArrayInputStream(jpeg));
    }

    private static WebResourceResponse noCover() {
        // A null response would fall through to the unrelated APK asset directory.
        return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found",
                Collections.emptyMap(), new ByteArrayInputStream(NO_COVER));
    }

    private byte[] readCover(String id) {
        try {
            Uri uri = ContentUris.withAppendedId(Media.EXTERNAL_CONTENT_URI, Long.parseLong(id));
            MediaMetadataRetriever metadata = new MediaMetadataRetriever();
            try {
                metadata.setDataSource(app, uri);
                byte[] jpeg = thumbnail(metadata.getEmbeddedPicture());
                if (jpeg != null) return jpeg;
            } finally {
                metadata.release();
            }
        } catch (Exception ignored) { }
        return NO_COVER;
    }

    private static byte[] thumbnail(byte[] data) {
        if (data == null || data.length > 16 * 1024 * 1024) return null;
        BitmapFactory.Options o = new BitmapFactory.Options();
        o.inJustDecodeBounds = true;
        BitmapFactory.decodeByteArray(data, 0, data.length, o);
        o.inJustDecodeBounds = false;
        while (Math.max(o.outWidth, o.outHeight) / Math.max(o.inSampleSize, 1) > 384) {
            o.inSampleSize = Math.max(o.inSampleSize, 1) * 2;
        }
        Bitmap bitmap = BitmapFactory.decodeByteArray(data, 0, data.length, o);
        if (bitmap == null) return null;
        try (ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            bitmap.compress(Bitmap.CompressFormat.JPEG, 80, out);
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        } finally {
            bitmap.recycle();
        }
    }

    JSONArray selected(Intent intent) throws Exception {
        Set<Uri> selected = new LinkedHashSet<>();
        ClipData items = intent.getClipData();
        if (items != null) {
            for (int i = 0; i < items.getItemCount(); i++) selected.add(items.getItemAt(i).getUri());
        } else {
            selected.add(intent.getData());
        }
        JSONArray result = new JSONArray();
        for (Uri uri : selected) {
            if (uri == null || !"content".equals(uri.getScheme())) continue;
            try {
                resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
                result.put(metadata(uri));
            } catch (Exception ignored) {
                // Skip malformed files and providers that do not grant lasting access.
            }
        }
        if (result.length() == 0) throw new IllegalArgumentException("No readable audio selected");
        return result;
    }

    JSONObject metadata(Uri uri) throws Exception {
        String name = null;
        try (Cursor cursor = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) name = cursor.getString(0);
        }
        MediaMetadataRetriever m = new MediaMetadataRetriever();
        try {
            m.setDataSource(app, uri);
            if (!"yes".equals(m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO)))
                throw new IllegalArgumentException("No audio track");
            String duration = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION);
            JSONObject song = track(uri,
                    or(m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE), name),
                    m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST),
                    m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM),
                    duration == null ? 0 : Long.parseLong(duration));
            song.put("genre", m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_GENRE));
            byte[] jpeg = thumbnail(m.getEmbeddedPicture());
            if (jpeg != null) song.put("art", "data:image/jpeg;base64," +
                    android.util.Base64.encodeToString(jpeg, android.util.Base64.NO_WRAP));
            return song;
        } finally {
            m.release();
        }
    }

    String textFile(Uri uri, int maxMiB) throws Exception {
        if (uri == null || !"content".equals(uri.getScheme())) throw new IllegalArgumentException();
        try (InputStream in = resolver.openInputStream(uri);
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            if (in == null) throw new IllegalArgumentException();
            byte[] buffer = new byte[8192];
            int count;
            while ((count = in.read(buffer)) > 0) {
                if (out.size() + count > maxMiB * 1024 * 1024) throw new IllegalArgumentException();
                out.write(buffer, 0, count);
            }
            return out.toString("UTF-8").replaceFirst("^\\uFEFF", "");
        }
    }
}
