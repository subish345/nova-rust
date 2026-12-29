package com.music.nova.ui.screens

import android.widget.Toast
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.music.nova.data.model.Song
import com.music.nova.download.DownloadState
import com.music.nova.download.Downloads
import com.music.nova.download.OpenGoldberg
import com.music.nova.ui.icons.SfIcons
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LosslessLibrary(download: (Song) -> Unit, play: (Song) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val saved by Downloads.saved.collectAsStateWithLifecycle()
    val count = OpenGoldberg.tracks.count { it.song.videoId in saved }
    SettingsGroup(header = "Lossless library", topSpacing = 0.dp) {
        SettingsRow(icon = SfIcons.Download, title = OpenGoldberg.ALBUM,
            subtitle = "24-bit FLAC  ·  ${OpenGoldberg.tracks.size} tracks  ·  $count saved",
            onClick = { open = true })
    }
    if (!open) return
    val active by Downloads.active.collectAsStateWithLifecycle()
    ModalBottomSheet(onDismissRequest = { open = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 22.dp)) {
            Text(OpenGoldberg.ALBUM, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
            Text("J. S. Bach  ·  ${OpenGoldberg.ARTIST}", style = MaterialTheme.typography.bodyLarge)
            Text("24-bit FLAC  ·  Internet Archive  ·  CC0", color = MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 8.dp))
            Text("Tap a track to listen. Use the arrow to save it in Downloads.",
                style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 10.dp))
        }
        LazyColumn(Modifier.fillMaxWidth().fillMaxHeight(0.75f), contentPadding = PaddingValues(bottom = 32.dp)) {
            items(OpenGoldberg.tracks, key = { it.song.videoId }) { track ->
                val song = track.song
                val id = song.videoId
                val status = active[id]
                val stored = id in saved
                val action = when {
                    stored -> "Play offline"
                    status is DownloadState.Running -> "${(status.fraction * 100).toInt()}%  ·  Cancel"
                    status is DownloadState.Queued -> "Queued  ·  Cancel"
                    status is DownloadState.Failed -> "Retry"
                    else -> "Stream"
                }
                Row(Modifier.fillMaxWidth().clickable {
                    when {
                        stored -> scope.launch {
                            val playable = Downloads.savedGoldbergSong(context, song)
                            if (playable == null) {
                                Toast.makeText(context, "File missing. Tap to download again.", Toast.LENGTH_SHORT).show()
                            } else {
                                play(playable)
                                open = false
                            }
                        }
                        else -> {
                            play(song)
                            open = false
                        }
                    }
                }.padding(horizontal = 18.dp).heightIn(min = 64.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(song.title, style = MaterialTheme.typography.titleMedium)
                        Text("${song.durationText}   ·   ${(track.size + 500_000) / 1_000_000} MB   ·   $action",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        if (status is DownloadState.Failed) Text(status.reason, style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.error)
                    }
                    if (stored) {
                        Icon(SfIcons.PlayCircle, "Play offline", tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.padding(horizontal = 11.dp).size(26.dp))
                    } else {
                        val running = status is DownloadState.Running || status is DownloadState.Queued
                        IconButton(onClick = { if (running) Downloads.cancel(id) else download(song) }) {
                            if (running) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                            else Icon(SfIcons.Download, "Download ${song.title}", tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(26.dp))
                        }
                    }
                }
            }
        }
    }
}
