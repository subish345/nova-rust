package com.music.nova.rust

import java.util.concurrent.ConcurrentHashMap

/** One loading point for the incremental ports. No song or profile data is logged. */
object NovaRust {
    private val mode = System.getProperty("nova.rust.mode", "auto")
    private val required = mode == "required"
    private val used = ConcurrentHashMap.newKeySet<String>()
    private val available by lazy {
        if (mode == "kotlin") return@lazy false
        try {
            val hostLibrary = System.getProperty("nova.rust.library")
            if (hostLibrary == null) System.loadLibrary("nova_core") else System.load(hostLibrary)
            true
        } catch (failure: UnsatisfiedLinkError) {
            if (required) throw failure
            false
        }
    }

    /** Tests must distinguish a successful Rust call from a correct Kotlin fallback. */
    fun wasUsed(feature: String): Boolean = feature in used

    fun <T : Any> runOrNull(feature: String, block: () -> T?): T? {
        if (!available) return null
        val result = try {
            block()
        } catch (failure: UnsatisfiedLinkError) {
            if (required) throw failure
            null
        }
        if (result != null) used.add(feature)
        else check(!required) { "Rust did not return a result for $feature" }
        return result
    }
}
