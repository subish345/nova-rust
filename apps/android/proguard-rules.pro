-keep class io.nova.music.Native { native <methods>; }
-keepclassmembers class io.nova.music.MainActivity$Bridge {
    @android.webkit.JavascriptInterface <methods>;
}
