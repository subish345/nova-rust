package com.music.nova.ui.screens

import android.content.ContentResolver
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.zxing.BinaryBitmap
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.music.nova.data.listentogether.JamInviteLink
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun PartyLinkDialog(onDismiss: () -> Unit) {
    val resolver = LocalContext.current.contentResolver
    val scope = rememberCoroutineScope()
    var value by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) scope.launch {
            val link = withContext(Dispatchers.IO) { runCatching { readInvite(resolver, uri) }.getOrNull() }
            if (link == null) error = "No readable QR code. Try a closer crop."
            else {
                value = link
                error = null
            }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Join by invite") },
        text = {
            Column {
                Text("Scan the host’s QR code with your camera, choose a screenshot or paste a link.")
                OutlinedTextField(value, { value = it.take(2048); error = null },
                    modifier = Modifier.padding(top = 12.dp), label = { Text("Invite link") }, maxLines = 3)
                TextButton(onClick = { photo.launch("image/*") }) { Text("Choose QR image") }
                error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                if (JamInviteLink.offer(value)) onDismiss() else error = "Enter a valid Nova invitation."
            }, enabled = value.isNotBlank()) { Text("Preview") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

private fun readInvite(resolver: ContentResolver, uri: Uri): String {
    require(uri.scheme == ContentResolver.SCHEME_CONTENT)
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
    require(options.outWidth > 0 && options.outHeight > 0)
    while (maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) > 2400) {
        options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
    }
    options.inJustDecodeBounds = false
    val image = checkNotNull(resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) })
    val (width, height) = image.width to image.height
    val pixels = IntArray(width * height)
    image.getPixels(pixels, 0, width, 0, 0, width, height)
    image.recycle()
    return QRCodeReader().decode(BinaryBitmap(HybridBinarizer(RGBLuminanceSource(width, height, pixels)))).text
}
