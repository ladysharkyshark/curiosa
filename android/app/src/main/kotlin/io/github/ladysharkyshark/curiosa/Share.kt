package io.github.ladysharkyshark.curiosa

import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import android.widget.Toast
import androidx.core.content.FileProvider
import androidx.core.net.toUri

/** Opens Android's share sheet with an address. Curiosa takes addresses too, but it is where this one comes from. */
fun Context.share(address: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, address)
    val own = arrayOf(ComponentName(this, MainActivity::class.java))
    startActivity(Intent.createChooser(send, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, own))
}

/** Opens an address in someone's browser, also if Android would open it in Curiosa. */
fun Context.browse(address: String) {
    val open = Intent(Intent.ACTION_VIEW, address.toUri())
    // Only browsers open every address.
    open.selector =
        Intent(Intent.ACTION_VIEW, Uri.fromParts("http", "", null)).addCategory(Intent.CATEGORY_BROWSABLE)
    try {
        startActivity(open)
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(this, labels.noBrowserApp, Toast.LENGTH_LONG).show()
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

/** Which version of Curiosa this is, such as "1.2.3". */
fun Context.version(): String = packageManager.getPackageInfo(packageName, 0).versionName ?: ""

/** Opens Android's page where someone allows which links Curiosa opens. */
fun Context.chooseLinks() {
    val own = Uri.fromParts("package", packageName, null)
    try {
        startActivity(Intent(Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS, own))
    } catch (_: ActivityNotFoundException) {
        // It is one press away from here.
        startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, own))
    }
}
