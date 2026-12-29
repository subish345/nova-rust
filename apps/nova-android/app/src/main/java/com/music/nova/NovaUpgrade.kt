package com.music.nova

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import java.io.File

/** Upgrade the earlier private build in this app's sandbox only. */
internal object NovaUpgrade {
    private const val OLD_PREFIX = "nikomusic_"

    // Run before providers or any settings readers can open the destination.
    // Encrypted stores bind their contents to their name and must be re-encrypted
    // separately by EncryptedPrefs. Plain credential fallbacks are ordinary XML.
    fun migratePreferences(context: Context) {
        val dir = File(context.dataDir, "shared_prefs")
        val names = dir.list()?.mapNotNull { file ->
            val xml = file.removeSuffix(".bak")
            if (!xml.startsWith(OLD_PREFIX) || !xml.endsWith(".xml")) return@mapNotNull null
            xml.removePrefix(OLD_PREFIX).removeSuffix(".xml")
        }?.toSet() ?: return
        for (name in names) {
            if (name == "auth" || name == "sources") continue
            val old = File(dir, "$OLD_PREFIX$name.xml")
            val backup = File(dir, "$OLD_PREFIX$name.xml.bak")
            val target = File(dir, "nova_$name.xml")
            if (target.exists() || File(dir, "nova_$name.xml.bak").exists()) continue
            // SharedPreferences restores the .bak after an interrupted write.
            val source = if (backup.exists()) backup else old
            if (source.renameTo(target)) {
                if (source == backup) old.delete()
            } else {
                android.util.Log.w("Nova", "Could not migrate the $name store")
            }
        }
    }

    // WorkManager persists the original class name for pending and periodic jobs.
    // New jobs use Nova's worker names and the standard factory.
    val pendingWork = object : androidx.work.WorkerFactory() {
        override fun createWorker(
            appContext: Context,
            workerClassName: String,
            workerParameters: androidx.work.WorkerParameters,
        ): androidx.work.ListenableWorker? = when (workerClassName) {
            "com.music.nikomusic.download.PlaylistSyncWorker" ->
                com.music.nova.download.PlaylistSyncWorker(appContext, workerParameters)
            "com.music.nikomusic.data.backup.DriveBackupWorker" ->
                com.music.nova.data.backup.DriveBackupWorker(appContext, workerParameters)
            else -> null
        }
    }

    fun restoreLauncher(context: Context) {
        val prefs = context.getSharedPreferences("nova_settings", Context.MODE_PRIVATE)
        if (prefs.contains("nova_launcher_migrated")) return
        val pm = context.packageManager
        val selected = AppIcon.entries.firstOrNull {
            val component = ComponentName(context.packageName, "com.music.nikomusic.${it.alias}")
            runCatching { pm.getComponentEnabledSetting(component) }.getOrNull() ==
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        }
        if (selected != null && AppIcon.current(context) == AppIcon.Default) {
            AppIcon.apply(context, selected)
        }
        prefs.edit().putBoolean("nova_launcher_migrated", true).apply()
    }
}
