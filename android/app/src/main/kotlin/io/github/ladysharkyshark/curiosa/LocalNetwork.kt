package io.github.ladysharkyshark.curiosa

import android.net.Uri
import java.net.Inet6Address
import java.net.InetAddress
import java.net.UnknownHostException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Whether a server is in the home network, for which Android wants a permission. */
suspend fun isAtHome(address: String): Boolean {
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
