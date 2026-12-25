package io.nova.music;

import java.io.IOException;
import okhttp3.Call;
import okhttp3.OkHttpClient;
import okhttp3.Request;

/** Credentials are attached only after an exact alias lookup in the native registry. */
final class LibraryTransport {
    private LibraryTransport() {}

    static String[] resolve(String address, boolean download) throws IOException {
        if (!address.startsWith("https://library.nova.invalid/")) return new String[] {address};
        String resolved = Native.media((download ? "download\n" : "play\n") + address);
        String[] fields = resolved.split("\n", -1);
        if (fields.length != 2 || !fields[0].startsWith("https://") || fields[1].isEmpty())
            throw new IOException("Disconnected library or unavailable download");
        return fields;
    }

    static Call.Factory factory() {
        OkHttpClient standard = new OkHttpClient.Builder().followSslRedirects(false).build();
        OkHttpClient privateClient = standard.newBuilder().followRedirects(false)
                .addInterceptor(chain -> {
                    Request request = chain.request();
                    String[] fields = resolve(request.url().toString(), false);
                    if (fields.length != 2) throw new IOException("Invalid library address");
                    return chain.proceed(request.newBuilder().url(fields[0])
                            .header("Authorization", fields[1]).build());
                }).build();
        return request -> ("library.nova.invalid".equals(request.url().host()) ? privateClient : standard)
                .newCall(request);
    }
}
