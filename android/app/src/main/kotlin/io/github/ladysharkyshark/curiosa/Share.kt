package io.github.ladysharkyshark.curiosa

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.core.content.FileProvider
import androidx.core.net.toUri

/** Opens Android's share sheet with an address. */
fun Context.share(address: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, address)
    startActivity(Intent.createChooser(send, null))
}

/** Opens an address in someone's browser. */
fun Context.browse(address: String) {
    try {
        startActivity(Intent(Intent.ACTION_VIEW, address.toUri()))
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(this, "There is no browser on this phone.", Toast.LENGTH_LONG).show()
    }
}

/** The same with a file, for text that is too long for other apps to take. */
fun Context.shareFile(name: String, text: String) {
    val folder = cacheDir.resolve("shared")
    folder.mkdirs()
    val file = folder.resolve(name)
    file.writeText(text)
    val address = FileProvider.getUriForFile(this, "$packageName.shared", file)
    val send =
        Intent(Intent.ACTION_SEND)
            .setType("text/plain")
            .putExtra(Intent.EXTRA_STREAM, address)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    startActivity(Intent.createChooser(send, null))
}
