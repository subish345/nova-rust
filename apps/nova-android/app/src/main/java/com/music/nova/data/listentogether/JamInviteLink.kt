package com.music.nova.data.listentogether

import android.content.Intent
import com.music.nova.BuildConfig
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder

data class ParsedJamInvite(
    val code: String,
    val serverUrl: String? = null,
)

/** Relays a Nova web or scheme invite from [com.music.nova.MainActivity] to Compose. */
object JamInviteLink {

    val ORIGIN: String
        get() = (BuildConfig.JAM_INVITE_ORIGIN.ifBlank { ListenTogether.defaultServer })
            .trim()
            .trimEnd('/')

    private const val EXTRA_CONSUMED = "nova.jamInviteConsumed"
    private const val CUSTOM_SCHEME = "nova"
    private const val CUSTOM_HOST = "party"

    private fun hostOf(origin: String): String? {
        if (!origin.startsWith("https://", ignoreCase = true)) return null
        return runCatching { URI(origin).host?.lowercase() }.getOrNull()
    }

    private val _pending = MutableStateFlow<ParsedJamInvite?>(null)
    val pending: StateFlow<ParsedJamInvite?> = _pending.asStateFlow()

    /** Reads a web invite from a cold launch or a new intent on the existing task. */
    fun consume(intent: Intent?): Boolean {
        if (
            intent == null ||
            intent.action != Intent.ACTION_VIEW ||
            intent.getBooleanExtra(EXTRA_CONSUMED, false)
        ) return false

        val invite = parseInvite(intent.dataString) ?: return false
        intent.putExtra(EXTRA_CONSUMED, true)
        _pending.value = invite
        return true
    }

    fun handled() {
        _pending.value = null
    }

    /** Returns the normalized party code only for the public invite URL shape. */
    fun parse(value: String?, defaultOrigin: String = ORIGIN): String? =
        parseInvite(value, defaultOrigin)?.code

    /**
     * Parses an incoming invite:
     * 1. `nova://party/<CODE>?server=<SERVER>`
     * 2. `<defaultOrigin>/invite/<CODE>?server=<SERVER>` (when `defaultOrigin` is HTTPS)
     */
    fun parseInvite(value: String?, defaultOrigin: String = ORIGIN): ParsedJamInvite? {
        val uri = runCatching { URI(value ?: return null) }.getOrNull() ?: return null
        val scheme = uri.scheme?.lowercase() ?: return null
        val host = uri.host?.lowercase() ?: return null
        if (uri.rawUserInfo != null || uri.rawFragment != null) return null
        val query = uri.rawQuery
        val server = extractQueryParam(query, "server")?.let { sanitizeServerUrl(it) ?: return null }

        // 1. Custom scheme: nova://party/<CODE> or nova://party?code=<CODE>
        if (scheme == CUSTOM_SCHEME && host == CUSTOM_HOST && uri.port == -1) {
            val pathPart = uri.path.orEmpty().trim('/').takeIf { it.isNotBlank() }
            val candidate = pathPart ?: extractQueryParam(query, "code") ?: return null
            val code = cleanCode(candidate) ?: return null
            return ParsedJamInvite(code = code, serverUrl = server)
        }

        // 2. Configured HTTPS web domain: <defaultOrigin>/invite/<CODE>
        val configuredHost = hostOf(defaultOrigin.trim().trimEnd('/'))
        if (scheme == "https" && configuredHost != null && host == configuredHost &&
            uri.port == URI(defaultOrigin.trim()).port) {
            val match = INVITE_PATH.matchEntire(uri.path.orEmpty()) ?: return null
            val code = match.groupValues[1].uppercase()
            return ParsedJamInvite(code = code, serverUrl = server)
        }

        return null
    }

    /** Custom HTTPS origins are accepted from explicit paste/scan only.
     * The user sees and approves the server before a preview is fetched. */
    fun parseSharedLink(value: String, defaultOrigin: String = ORIGIN): ParsedJamInvite? {
        val link = value.trim()
        WifiHost.parse(link)?.let { return it }
        parseInvite(link, defaultOrigin)?.let { return it }
        val uri = runCatching { URI(link) }.getOrNull() ?: return null
        if (uri.scheme != "https" || uri.rawUserInfo != null || uri.host == null ||
            uri.rawQuery != null || uri.rawFragment != null) return null
        val code = uri.rawPath.substringAfterLast("/invite/", "")
        if (!code.matches(Regex("[a-zA-Z0-9]{6}"))) return null
        val host = sanitizeServerUrl(link.substringBeforeLast("/invite/")) ?: return null
        return ParsedJamInvite(code.uppercase(), host)
    }

    fun offer(link: String): Boolean {
        _pending.value = parseSharedLink(link) ?: return false
        return true
    }

    fun url(code: String, customServer: String? = null, defaultOrigin: String = ORIGIN): String {
        val normalizedCode = code.uppercase()
        val base = customServer?.trim()?.trimEnd('/')
        base?.let(WifiHost::endpoint)?.let { return it.link(normalizedCode) }
        val cleanOrigin = defaultOrigin.trim().trimEnd('/')
        return when {
            !base.isNullOrBlank() && !base.equals(cleanOrigin, ignoreCase = true) ->
                "$base/invite/$normalizedCode"
            cleanOrigin.isNotBlank() ->
                "$cleanOrigin/invite/$normalizedCode"
            else ->
                schemeUrl(normalizedCode, null)
        }
    }

    fun schemeUrl(code: String, customServer: String? = null): String {
        val normalizedCode = code.uppercase()
        val base = customServer?.trim()?.trimEnd('/')
        return if (!base.isNullOrBlank()) {
            val encoded = runCatching { URLEncoder.encode(base, "UTF-8") }.getOrDefault(base)
            "nova://party/$normalizedCode?server=$encoded"
        } else {
            "nova://party/$normalizedCode"
        }
    }

    private fun cleanCode(raw: String): String? {
        val cleaned = raw.takeIf { it.matches(Regex("[a-zA-Z0-9]{6}")) }?.uppercase() ?: return null
        return if (cleaned.length == ListenTogether.CODE_LENGTH) cleaned else null
    }

    private fun extractQueryParam(query: String?, paramName: String): String? {
        if (query.isNullOrBlank()) return null
        return query.split('&').asSequence()
            .map { it.split('=', limit = 2) }
            .firstOrNull { it.isNotEmpty() && it[0].equals(paramName, ignoreCase = true) }
            ?.getOrNull(1)
            ?.let { runCatching { URLDecoder.decode(it, "UTF-8") }.getOrDefault(it) }
    }

    private fun sanitizeServerUrl(raw: String?): String? {
        val trimmed = raw?.trim()?.trimEnd('/') ?: return null
        if (trimmed.isBlank()) return null
        val valid = ListenTogether.parseAndNormalizeServerUrl(trimmed) as? ServerUrlValidationResult.Valid
            ?: return null
        val url = valid.normalizedUrl
        if (!url.startsWith("https://")) return null
        if (url.contains("/nova-wifi/") && WifiHost.endpoint(url)?.base != url) return null
        return url
    }

    private val INVITE_PATH = Regex("""/invite/([A-Za-z0-9]{${ListenTogether.CODE_LENGTH}})""")
}

