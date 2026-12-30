package io.nova.music;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.os.Bundle;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import java.util.Collections;

// Dedicated player, with no Nova JavascriptInterface or access to local files.
public final class VideoActivity extends Activity {
    private WebView video;
    @SuppressLint("SetJavaScriptEnabled")
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        String id = getIntent().getStringExtra("video");
        if (id == null || !id.matches("[A-Za-z0-9_-]{11}")) { finish(); return; }
        video = new WebView(this);
        video.setBackgroundColor(android.graphics.Color.BLACK);
        WebSettings settings = video.getSettings();
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        video.setWebChromeClient(new WebChromeClient());
        video.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView web, WebResourceRequest request) {
                if (!request.isForMainFrame()) return false;
                if (request.hasGesture() && "https".equals(request.getUrl().getScheme())) {
                    try { startActivity(new android.content.Intent(android.content.Intent.ACTION_VIEW, request.getUrl())); }
                    catch (android.content.ActivityNotFoundException ignored) {}
                }
                return true;
            }
        });
        setContentView(video);
        video.loadUrl("https://www.youtube.com/embed/" + id + "?playsinline=1",
                Collections.singletonMap("Referer", "https://" + getPackageName() + "/"));
    }
    @Override protected void onPause() { if (video != null) video.onPause(); super.onPause(); }
    @Override protected void onResume() { super.onResume(); if (video != null) video.onResume(); }
    @Override protected void onDestroy() {
        if (video != null) {
            if (video.getParent() instanceof android.view.ViewGroup group) group.removeView(video);
            video.destroy();
        }
        super.onDestroy();
    }
}
