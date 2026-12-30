package io.nova.music;

import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Process;
import android.content.pm.PackageManager;
import androidx.core.content.FileProvider;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.util.Locale;
import java.util.UUID;
import javax.net.ssl.HttpsURLConnection;

/** Finite, user-requested direct audio transfers. Private requests use native session headers. */
final class Transfers {
    private static final long LIMIT = 256L * 1024 * 1024;
    private final Context app;
    private final Imports imports;

    Transfers(Context context, Imports imports) {
        this.app = context.getApplicationContext();
        this.imports = imports;
    }

    private static URL publicLink(String value) throws Exception {
        URL url = new URL(value);
        if (!"https".equals(url.getProtocol()) || url.getHost().isEmpty() || url.getUserInfo() != null)
            throw new IOException("An HTTPS audio link is required");
        return url;
    }

    JSONObject download(String address, String title) throws Exception {
        String[] media=LibraryTransport.resolve(address,true);
        URL url = publicLink(media[0]);
        for (int hops = 0; hops <= 4; hops++) {
            HttpsURLConnection connection = (HttpsURLConnection) url.openConnection();
            try {
                if(media.length>1)connection.setRequestProperty(LibraryTransport.header(address),media[1]);
                connection.setUseCaches(false);
                connection.setInstanceFollowRedirects(false);
                connection.setConnectTimeout(12000);
                connection.setRequestProperty("User-Agent", PlaybackService.AGENT);
                connection.setReadTimeout(20000);
                connection.setRequestProperty("Accept", "audio/*, application/octet-stream");
                int code = connection.getResponseCode();
                if (code == 301 || code == 302 || code == 303 || code == 307 || code == 308) {
                    if(media.length>1)throw new IOException("Private media redirects are disabled");
                    url = publicLink(new URL(url, connection.getHeaderField("Location")).toString());
                    continue;
                }
                if (code != 200 || connection.getContentLengthLong() > LIMIT)
                    throw new IOException("Track unavailable or too large");
                try (InputStream body = connection.getInputStream()) {
                    return copy(body, title, true);
                }
            } finally {
                connection.disconnect();
            }
        }
        throw new IOException("Too many redirects");
    }

    private JSONObject copy(InputStream input, String title, boolean downloaded) throws Exception {
        if (input == null) throw new IOException("Cannot open audio");
        File root = new File(app.getFilesDir(), "music");
        if (!root.isDirectory() && !root.mkdirs()) throw new IOException("Cannot store audio");
        File tmp = File.createTempFile("transfer-", ".part", root);
        File target = new File(root, UUID.randomUUID() + ".audio");
        boolean keep = false;
        try {
            try (FileOutputStream output = new FileOutputStream(tmp)) {
                byte[] buffer = new byte[32768];
                long total = 0;
                int size;
                while ((size = input.read(buffer)) != -1) {
                    total += size;
                    if (total > LIMIT || Thread.currentThread().isInterrupted())
                        throw new IOException("Transfer interrupted");
                    output.write(buffer, 0, size);
                }
            }
            if (!tmp.renameTo(target)) throw new IOException("Cannot save audio");
            Uri uri = FileProvider.getUriForFile(app, app.getPackageName() + ".fileprovider", target);
            JSONObject song = imports.metadata(uri);
            if (song.optDouble("duration", 0) <= 0) throw new IOException("No duration");
            if (!title.isEmpty()) song.put("title", title);
            else if (target.getName().equals(song.optString("title"))) song.put("title", "Imported audio");
            song.put("downloaded", downloaded);
            keep = true;
            return song;
        } finally {
            if (!keep) {
                tmp.delete();
                target.delete();
            }
        }
    }

    JSONObject receive(Intent intent) throws Exception {
        String action = intent.getAction();
        Uri uri = intent.getData();
        if (android.provider.MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH.equals(action)) {
            String query = intent.getStringExtra(android.app.SearchManager.QUERY);
            if (query != null && query.length() > 512) return null;
            JSONObject found = Library.search(app, query);
            if (found == null) throw new IOException("Nothing matched");
            return new JSONObject().put("type", "tracks").put("tracks", new JSONArray().put(found));
        }
        if (Intent.ACTION_SEND.equals(action)) {
            String text = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (text == null || text.length() > 4096) return null;
            for (String word : text.split("\\s+")) {
                if (!word.startsWith("https://")) continue;
                try {
                    String url = publicLink(word).toString();
                    return new JSONObject().put("type", "share").put("url", url);
                } catch (Exception ignored) { continue; }
            }
            return null;
        }
        if (!Intent.ACTION_VIEW.equals(action) || uri == null) return null;
        if ("nova".equals(uri.getScheme()) && "party".equals(uri.getHost())) {
            String code = uri.getLastPathSegment();
            if (code != null && code.matches("[a-zA-Z0-9]{6}")) return new JSONObject()
                    .put("type", "invite").put("code", code.toUpperCase(Locale.ROOT));
            return null;
        }
        if (!"content".equals(uri.getScheme()) || intent.getType() == null ||
                !intent.getType().startsWith("audio/") ||
                app.checkUriPermission(uri, Process.myPid(), Process.myUid(),
                        Intent.FLAG_GRANT_READ_URI_PERMISSION) != PackageManager.PERMISSION_GRANTED) return null;
        JSONArray tracks;
        if ((intent.getFlags() & Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION) != 0) {
            // Only the explicitly granted VIEW URI, never unrelated ClipData items.
            tracks = imports.selected(new Intent().setData(uri));
        } else {
            try (InputStream audio = app.getContentResolver().openInputStream(uri)) {
                tracks = new JSONArray().put(copy(audio, "", false));
            }
        }
        return new JSONObject().put("type", "tracks").put("tracks", tracks);
    }
}
