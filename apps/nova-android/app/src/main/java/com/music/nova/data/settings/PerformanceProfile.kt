package com.music.nova.data.settings

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.database.ContentObserver
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings

enum class PerformanceProfile { LIGHT, SYSTEM, HIGH }

internal data class PerformancePolicy(
    val lessMotion: Boolean,
    val lessBlur: Boolean,
    val simpleGlass: Boolean,
    val analysis: AutomixPerformanceMode,
)

internal fun PerformanceProfile.policy(
    saved: PerformancePolicy, batterySaver: Boolean, motionDisabled: Boolean,
): PerformancePolicy = when {
    this == PerformanceProfile.LIGHT || (this == PerformanceProfile.SYSTEM && batterySaver) ->
        PerformancePolicy(true, true, true, AutomixPerformanceMode.EFFICIENT)
    this == PerformanceProfile.HIGH ->
        PerformancePolicy(motionDisabled, false, false, AutomixPerformanceMode.PERFORMANCE)
    else -> saved.copy(lessMotion = saved.lessMotion || motionDisabled)
}

// The settings singleton owns both observers for the application lifetime.
internal fun observeDevicePerformance(context: Context, update: (Boolean, Boolean) -> Unit) {
    val power = context.getSystemService(PowerManager::class.java)
    val key = Settings.Global.ANIMATOR_DURATION_SCALE
    fun refresh() = update(
        power.isPowerSaveMode,
        Settings.Global.getFloat(context.contentResolver, key, 1f) == 0f,
    )
    androidx.core.content.ContextCompat.registerReceiver(context, object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = refresh()
    }, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED),
        androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
    context.contentResolver.registerContentObserver(Settings.Global.getUriFor(key), false,
        object : ContentObserver(Handler(Looper.getMainLooper())) {
            override fun onChange(selfChange: Boolean) = refresh()
        })
    refresh()
}
