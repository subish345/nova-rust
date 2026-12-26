package io.nova.music;

final class Native {
    static { System.loadLibrary("nova_jni"); }
    static native void googleGrant(String token);
    static native String online(String input);
    static native String media(String input);
    static native String dispatch(String input);
}
