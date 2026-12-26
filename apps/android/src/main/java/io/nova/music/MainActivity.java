package io.nova.music;

import android.Manifest;
import com.google.android.gms.auth.api.identity.AuthorizationRequest;
import com.google.android.gms.auth.api.identity.AuthorizationResult;
import com.google.android.gms.auth.api.identity.Identity;
import com.google.android.gms.common.api.Scope;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.webkit.ConsoleMessage;
import android.webkit.JavascriptInterface;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.media3.session.MediaController;
import androidx.media3.session.SessionToken;
import androidx.webkit.WebViewAssetLoader;
import com.google.common.util.concurrent.ListenableFuture;
import org.json.JSONArray;
import org.json.JSONObject;
import java.io.ByteArrayInputStream;
import java.util.Collections;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    private static final String DOMAIN = WebViewAssetLoader.DEFAULT_DOMAIN;
    private static final String HOME = "https://" + DOMAIN + "/index.html";
    private static final String CSP = "default-src 'self'; script-src 'self'; frame-src 'none'; object-src 'none'; "
            + "base-uri 'none'; form-action 'none'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; "
            + "connect-src 'self' https: wss:; img-src 'self' https: data: blob:; media-src 'self' https: blob:";
    private static final int TRACKS = 100, LYRICS = 101, SCAN = 102, SPOTIFY_FILE = 103;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final ExecutorService files = Executors.newSingleThreadExecutor();
    private final ExecutorService catalog = Executors.newFixedThreadPool(3);
    private final ExecutorService network = Executors.newSingleThreadExecutor();
    private Imports imports;
    private Transfers transfers;
    private boolean ready;
    private WebView web;
    private ListenableFuture<MediaController> connection;
    private Long pending;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        imports = new Imports(this);
        transfers = new Transfers(this, imports);
        SessionToken token = new SessionToken(this, new ComponentName(this, PlaybackService.class));
        connection = new MediaController.Builder(this, token).buildAsync();
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        web = new WebView(this);
        web.setBackgroundColor(Color.rgb(13, 13, 17));
        android.widget.FrameLayout safeArea = new android.widget.FrameLayout(this);
        safeArea.addView(web);
        ViewCompat.setOnApplyWindowInsetsListener(safeArea, (view, insets) -> {
            Insets system = insets.getInsets(WindowInsetsCompat.Type.systemBars()
                    | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime());
            view.setPadding(system.left, system.top, system.right, system.bottom);
            return WindowInsetsCompat.CONSUMED;
        });
        setContentView(safeArea);
        configureWebView();
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::handleBack);
        }
        web.loadUrl(HOME);
    }

    @SuppressLint({"SetJavaScriptEnabled", "JavascriptInterface"})
    private void configureWebView() {
        WebSettings settings = web.getSettings();
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setSaveFormData(false);
        WebViewAssetLoader loader = new WebViewAssetLoader.Builder()
                .addPathHandler("/cover/", imports::cover)
                .addPathHandler("/", new WebViewAssetLoader.AssetsPathHandler(this)).build();
        web.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                if (!DOMAIN.equals(request.getUrl().getHost())) return request.isForMainFrame() ? missing() : null;
                if ("/favicon.ico".equals(request.getUrl().getPath())) return missing();
                WebResourceResponse response = loader.shouldInterceptRequest(request.getUrl());
                if (response == null) return missing();
                if (request.isForMainFrame()) {
                    if (!HOME.equals(request.getUrl().toString())) return missing();
                    response.setResponseHeaders(Collections.singletonMap("Content-Security-Policy", CSP));
                }
                return response;
            }
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                return true;
            }
        });
        web.setWebChromeClient(new WebChromeClient() {
            @Override public boolean onConsoleMessage(ConsoleMessage message) { return true; }
        });
        web.addJavascriptInterface(new Bridge(), "NovaNative");
    }

    private static WebResourceResponse missing() {
        return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found",
                Collections.emptyMap(), new ByteArrayInputStream(new byte[0]));
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (ready) deliverIntent();
    }

    private void deliverIntent() {
        Intent intent = getIntent();
        if (intent == null || Intent.ACTION_MAIN.equals(intent.getAction())) return;
        setIntent(null);
        files.execute(() -> {
            try {
                JSONObject data = transfers.receive(intent);
                if (data == null) return;
                String js = "window.novaIntent?.(JSON.parse(" + JSONObject.quote(data.toString()) + "))";
                main.post(() -> {
                    if (!isDestroyed() && !isFinishing()) web.evaluateJavascript(js, null);
                });
            } catch (Exception e) {
                main.post(() -> android.widget.Toast.makeText(getApplicationContext(),
                        "Unable to open the shared audio", android.widget.Toast.LENGTH_SHORT).show());
            }
        });
    }

    // Legacy dispatch through API 32. Newer versions use the platform
    // OnBackInvokedDispatcher registered by onCreate above.
    @SuppressLint("GestureBackNavigation")
    @Override public void onBackPressed() { handleBack(); }

    private void handleBack() {
        web.evaluateJavascript("typeof window.novaBack==='function' && window.novaBack()", handled -> {
            if (!"true".equals(handled)) moveTaskToBack(true);
        });
    }

    @Override protected void onDestroy() {
        MediaController.releaseFuture(connection);
        worker.shutdown();
        files.shutdown();
        network.shutdownNow();
        catalog.shutdownNow();
        web.removeJavascriptInterface("NovaNative");
        web.destroy();
        super.onDestroy();
    }

    private void reply(long id, Object value, String error) {
        // JSON-encode data and keep it separate from executable code.
        String args = new JSONArray().put(id).put(value).put(error).toString();
        String script = "window.novaReply.apply(null, JSON.parse(" + JSONObject.quote(args) + "))";
        main.post(() -> {
            if (!isDestroyed() && !isFinishing()) web.evaluateJavascript(script, null);
        });
    }

    private static final int AUTHORIZE = 124;
    private static final String YOUTUBE_SCOPE = "https://www.googleapis.com/auth/youtube.readonly";
    private Long signingIn;

    private void google(long id) {
        if (signingIn != null) { reply(id, null, "Sign-in already active"); return; }
        signingIn = id;
        AuthorizationRequest request = AuthorizationRequest.builder()
                .setRequestedScopes(Collections.singletonList(new Scope(YOUTUBE_SCOPE))).build();
        Identity.getAuthorizationClient(this).authorize(request)
            .addOnSuccessListener(this, result -> {
                if (!result.hasResolution()) { finishGoogle(result); return; }
                try {
                    startIntentSenderForResult(result.getPendingIntent().getIntentSender(), AUTHORIZE,
                            null, 0, 0, 0);
                } catch (Exception e) { finishGoogle(null); }
            }).addOnFailureListener(this, e -> finishGoogle(null));
    }

    private void finishGoogle(AuthorizationResult result) {
        if (signingIn == null) return;
        long id = signingIn;
        signingIn = null;
        if (result == null || result.getAccessToken() == null || !result.getGrantedScopes().contains(YOUTUBE_SCOPE)) {
            reply(id, null, "Google authorization cancelled or unavailable. Check Play services and the app signing certificate registration.");
            return;
        }
        Native.googleGrant(result.getAccessToken());
        reply(id, null, null);
    }

    private void video(long id, JSONObject data) {
        String key = data.optString("video");
        if (!key.matches("[A-Za-z0-9_-]{11}")) { reply(id, null, "Invalid video ID"); return; }
        try {
            Intent intent = data.optBoolean("external")
                ? new Intent(Intent.ACTION_VIEW, android.net.Uri.parse("https://music.youtube.com/watch?v=" + key))
                : new Intent(this, VideoActivity.class).putExtra("video", key);
            startActivity(intent);
            reply(id, null, null);
        } catch (RuntimeException error) { reply(id, null, "Cannot open YouTube"); }
    }

    private void online(long id, JSONObject data) {
        try {
            JSONObject result = new JSONObject(Native.online(data.toString()));
            if (result.has("launch")) {
                String destination = result.getString("launch");
                main.post(() -> {
                    if (isDestroyed() || isFinishing()) return;
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, android.net.Uri.parse(destination)));
                        reply(id, null, null);
                    } catch (RuntimeException ex) {
                        if ("login".equals(data.optString("method"))) {
                            Native.online("{\"method\":\"logout\"}");
                        }
                        reply(id, null, "Check your default browser");
                    }
                });
            } else if (result.has("error")) {
                reply(id, null, result.getString("error"));
            } else {
                reply(id, result, null);
            }
        } catch (Exception e) {
            reply(id, null, "Online request failed");
        }
    }

    private final class Bridge {
        @JavascriptInterface public void request(String json) {
            if (worker.isShutdown()) return;
            worker.execute(() -> {
                long id;
                JSONObject data;
                String op;
                try {
                    data = new JSONObject(json);
                    id = data.getLong("id");
                    op = data.getString("op");
                } catch (Exception invalid) { return; }
                try {
                    switch (op) {
                        case "ready" -> main.post(() -> {
                            ready = true;
                            deliverIntent();
                            reply(id, null, null);
                        });
                        case "systemBars" -> main.post(() -> {
                            if (isDestroyed()) return;
                            var bars = WindowCompat.getInsetsController(getWindow(), web);
                            bars.setAppearanceLightStatusBars(data.optBoolean("light"));
                            bars.setAppearanceLightNavigationBars(data.optBoolean("light"));
                            if (data.optBoolean("hidden")) bars.hide(WindowInsetsCompat.Type.statusBars());
                            else bars.show(WindowInsetsCompat.Type.statusBars());
                            getSharedPreferences("preferences", MODE_PRIVATE).edit()
                                    .putBoolean("stopRemoved", data.optBoolean("stopRemoved")).apply();
                            reply(id, null, null);
                        });
                        case "download" -> network.execute(() -> {
                            try {
                                if (data.optBoolean("wifiOnly")) {
                                    android.net.ConnectivityManager cm = getSystemService(android.net.ConnectivityManager.class);
                                    var caps = cm.getNetworkCapabilities(cm.getActiveNetwork());
                                    if (caps == null || !caps.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI)) {
                                        reply(id, null, "Connect to Wi-Fi to start downloads");
                                        return;
                                    }
                                }
                                reply(id, transfers.download(data.getString("url"), data.optString("title")), null);
                            } catch (Exception e) {
                                reply(id, null, "Choose a direct HTTPS audio file up to 256 MB");
                            }
                        });
                        case "googleLogin" -> main.post(() -> google(id));
                        case "youtubePlayer" -> main.post(() -> video(id, data));
                        case "online" -> catalog.execute(() -> online(id, data));
                        case "engine" -> reply(id, Native.dispatch(data.getString("input")), null);
                        case "load" -> reply(id, Vault.load(MainActivity.this), null);
                        case "save" -> {
                            Vault.save(MainActivity.this, data.getString("data"));
                            reply(id, null, null);
                        }
                        case "lyrics", "scan", "import", "spotifyFile", "settingsFile" -> main.post(() -> choose(id, op));
                        default -> connection.addListener(() -> {
                            if (isDestroyed()) return;
                            try {
                                if (!connection.get().isConnected()) throw new IllegalStateException();
                                reply(id, PlaybackService.command(op, data), null);
                            } catch (UnsupportedOperationException e) {
                                reply(id, null, "Equalizer unavailable on this device");
                            } catch (Exception e) {
                                reply(id, null, "Could not apply playback command");
                            }
                        }, main::post);
                    }
                } catch (Exception e) {
                    reply(id, null, "Nova couldn't complete " + op);
                }
            });
        }
    }

    private void choose(long id, String op) {
        if (isDestroyed()) return;
        if (pending != null) {
            reply(id, null, "Finish choosing files first");
            return;
        }
        pending = id;
        try {
            if ("scan".equals(op)) {
                String permission = Build.VERSION.SDK_INT >= 33 ? Manifest.permission.READ_MEDIA_AUDIO
                        : Manifest.permission.READ_EXTERNAL_STORAGE;
                if (checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) read(SCAN, null);
                else requestPermissions(new String[]{permission}, SCAN);
                return;
            }
            boolean export = "spotifyFile".equals(op) || "settingsFile".equals(op);
            boolean lyrics = "lyrics".equals(op);
            boolean document = lyrics || export;
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(document ? "*/*" : "audio/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE, !document)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
            startActivityForResult(intent, export ? SPOTIFY_FILE : lyrics ? LYRICS : TRACKS);
        } catch (Exception unavailable) {
            pending = null;
            reply(id, null, "File browser unavailable");
        }
    }

    @Override protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        if (request == AUTHORIZE) {
            try {
                finishGoogle(result == RESULT_OK && intent != null
                    ? Identity.getAuthorizationClient(this).getAuthorizationResultFromIntent(intent) : null);
            } catch (Exception e) { finishGoogle(null); }
            return;
        }
        if (pending == null || (request != TRACKS && request != LYRICS && request != SPOTIFY_FILE)) return;
        if (result == RESULT_OK && intent != null) read(request, intent);
        else {
            reply(pending, request == TRACKS ? new JSONArray() : "", null);
            pending = null;
        }
    }

    @Override public void onRequestPermissionsResult(int request, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(request, permissions, grants);
        if (request != SCAN || pending == null) return;
        if (grants.length > 0 && grants[0] == PackageManager.PERMISSION_GRANTED) read(SCAN, null);
        else {
            reply(pending, null, "Allow music access to scan, or import individual files");
            pending = null;
        }
    }

    private void read(int request, Intent result) {
        long id = pending;
        pending = null;
        files.execute(() -> {
            try {
                Object value = switch (request) {
                    case SCAN -> imports.scan();
                    case TRACKS -> imports.selected(result);
                    default -> imports.textFile(result.getData(), request == SPOTIFY_FILE ? 8 : 1);
                };
                reply(id, value, null);
            } catch (Exception e) {
                reply(id, null, request == SPOTIFY_FILE ? "Choose a JSON file up to 8 MiB" :
                        request == LYRICS ? "Choose a UTF-8 lyrics file up to 1 MB" :
                        "Unable to read these tracks. Choose accessible local audio files.");
            }
        });
    }
}
