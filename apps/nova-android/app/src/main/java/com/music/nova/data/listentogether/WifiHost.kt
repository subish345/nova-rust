package com.music.nova.data.listentogether

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.annotation.Keep
import java.net.Inet4Address
import java.nio.ByteBuffer
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager
import okhttp3.OkHttpClient

/** An ephemeral host. No listener is started until the user creates a local room. */
@Keep
internal object WifiHost {
    private external fun startNative(ip: Int): String
    private external fun stopNative()
    private var hosted: String? = null

    fun start(context: Context): String {
        val manager = context.getSystemService(ConnectivityManager::class.java)
        val ip = manager.allNetworks.asSequence().filter {
            manager.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
        }.flatMap { manager.getLinkProperties(it)?.linkAddresses.orEmpty() }
            .map { it.address }.filterIsInstance<Inet4Address>().firstOrNull { it.isSiteLocalAddress }
            ?: error("Connect to a Wi-Fi network with a private IPv4 address first.")
        System.loadLibrary("novaroom")
        val base = startNative(ByteBuffer.wrap(ip.address).int)
        check(endpoint(base) != null) { "Could not start a Wi-Fi room on this network." }
        hosted = base
        return base
    }

    fun isHosting(base: String) = base == hosted

    fun stopUnless(keep: String?) {
        if (hosted != null && hosted != keep) {
            stopNative()
            hosted = null
        }
    }

    // Keep the two ports and the leaf certificate fingerprint together on the invite.
    // The web port serves only the browser handoff. It never receives a room token.
    data class Endpoint(val ip: String, val tls: Int, val web: Int, val pin: String) {
        val base get() = "https://$ip:$tls/nova-wifi/$web/$pin"
        fun link(code: String) = "http://$ip:$web/invite/$code#$tls.$pin"
    }
    private val basePattern = Regex("""https://([0-9.]+):([0-9]{1,5})/nova-wifi/([0-9]{1,5})/([0-9a-f]{64})(?:/.*)?""")
    private val linkPattern = Regex("""http://([0-9.]+):([0-9]{1,5})/invite/([a-zA-Z0-9]{6})#([0-9]{1,5})\.([0-9a-f]{64})""")

    fun endpoint(url: String): Endpoint? {
        val (ip, tls, web, pin) = basePattern.matchEntire(url)?.destructured ?: return null
        val parts = ip.split('.').map { it.toIntOrNull() ?: return null }
        if (parts.size != 4 || parts.any { it !in 0..255 } || parts.joinToString(".") != ip) return null
        if (!(parts[0] == 10 || parts[0] == 172 && parts[1] in 16..31 || parts[0] == 192 && parts[1] == 168)) return null
        if (tls.toInt() !in 1024..65535 || web.toInt() !in 1024..65535) return null
        return Endpoint(ip, tls.toInt(), web.toInt(), pin)
    }

    fun parse(link: String): ParsedJamInvite? {
        val (ip, web, code, tls, pin) = linkPattern.matchEntire(link)?.destructured ?: return null
        val room = endpoint("https://$ip:$tls/nova-wifi/$web/$pin") ?: return null
        return ParsedJamInvite(code.uppercase(), room.base)
    }

    /** Only the temporary client for this room uses its one pinned certificate.
     * OkHttp still verifies the IP address against the certificate SAN. */
    fun configure(builder: OkHttpClient.Builder, pin: String) {
        val trust = object : X509TrustManager {
            override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
                throw CertificateException("No client certificates")
            }
            override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
                val cert = chain.singleOrNull() ?: throw CertificateException("Unexpected certificate chain")
                cert.checkValidity()
                val actual = MessageDigest.getInstance("SHA-256").digest(cert.encoded)
                    .joinToString("") { "%02x".format(it) }
                if (pin != actual) throw CertificateException("The room certificate changed")
            }
        }
        val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
        builder.sslSocketFactory(tls.socketFactory, trust).followRedirects(false)
    }
}
