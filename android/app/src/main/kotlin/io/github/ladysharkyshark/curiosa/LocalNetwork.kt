package io.github.ladysharkyshark.curiosa

import android.net.Uri
import android.os.Build
import java.net.Inet6Address
import java.net.InetAddress
import java.net.UnknownHostException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Whether Android wants a permission for reaching this server, because it is in the home network. Versions before 17
 * let every app do that, and don't know the permission.
 */
suspend fun needsLocalNetwork(address: String): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.CINNAMON_BUN) return false
    val typed = address.trim()
    val host = Uri.parse(if ("://" in typed) typed else "https://$typed").host ?: return false
    // Without the permission, Android doesn't even look these up.
    if (host.endsWith(".local")) return true
    return withContext(Dispatchers.IO) {
        try {
            InetAddress.getAllByName(host.trim('[', ']')).any(::isLocal)
        } catch (_: UnknownHostException) {
            false
        }
    }
}

private fun isLocal(address: InetAddress): Boolean {
    if (address.isSiteLocalAddress || address.isLinkLocalAddress) return true
    val bytes = address.address.map { it.toInt() and 0xff }
    // Unique local addresses, and those that providers and some VPNs share.
    return if (address is Inet6Address) bytes[0] and 0xfe == 0xfc
    else bytes[0] == 100 && bytes[1] in 64..127
}
