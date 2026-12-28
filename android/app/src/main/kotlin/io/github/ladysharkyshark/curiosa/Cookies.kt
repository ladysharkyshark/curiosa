package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.CookieManagerCompat
import androidx.webkit.WebViewFeature
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.coroutines.resume
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** Three cookies, as a site could set them after a login. The names say what is special. */
private val cookies =
    listOf(
        "hidden=1; Path=/; HttpOnly; Max-Age=86400",
        "plain=2; Path=/; Max-Age=86400",
        "session=3; Path=/account; HttpOnly; SameSite=Lax",
    )

/**
 * Opens a page of our own in the web view, and looks whether we get all its cookies with their domain, path
 * and end. Logging in to a site will need that.
 */
suspend fun checkCookies(context: Context): List<String> =
    withContext(Dispatchers.Main) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)) {
            return@withContext listOf("PROBLEM: this web view only gives names and values")
        }
        val manager = CookieManager.getInstance()
        manager.removeAll()
        val server = withContext(Dispatchers.IO) { ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")) }
        val address = "http://127.0.0.1:${server.localPort}/account/"
        val thread = Thread { answer(server) }.apply { start() }
        val web = WebView(context)
        try {
            val loaded = CompletableDeferred<Boolean>()
            web.webViewClient =
                object : WebViewClient() {
                    override fun onPageFinished(view: WebView, url: String) {
                        loaded.complete(true)
                    }

                    override fun onRenderProcessGone(
                        view: WebView,
                        detail: RenderProcessGoneDetail,
                    ): Boolean {
                        loaded.complete(false)
                        return true
                    }
                }
            web.loadUrl(address)
            if (withTimeoutOrNull(20.seconds) { loaded.await() } != true) {
                return@withContext listOf("PROBLEM: the page did not load")
            }
            val found = CookieManagerCompat.getCookieInfo(manager, address)
            val missing = cookies.map { it.substringBefore('=') }.filter { name ->
                found.none { it.startsWith("$name=") }
            }
            manager.removeAll()
            val left = manager.getCookie(address)
            buildList {
                addAll(found)
                if (missing.isNotEmpty()) add("PROBLEM: missing: $missing")
                if (left != null) add("PROBLEM: they can't be deleted")
            }
        } finally {
            web.destroy()
            withContext(Dispatchers.IO) { server.close() }
            thread.interrupt()
        }
    }

private suspend fun CookieManager.removeAll() = suspendCancellableCoroutine { waiting ->
    removeAllCookies { waiting.resume(Unit) }
}

/**
 * Answers until the server is closed. Only the page itself sets cookies: the web view also asks for an icon,
 * perhaps only after we deleted them.
 */
private fun answer(server: ServerSocket) {
    val setCookies = cookies.joinToString("") { "Set-Cookie: $it\r\n" }
    val page = "<!doctype html><title>Made up</title>"
    val found =
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: ${page.length}\r\n" +
            "${setCookies}Connection: close\r\n\r\n$page"
    val notFound = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    while (!server.isClosed) {
        try {
            server.accept().use { client ->
                val lines = client.getInputStream().bufferedReader()
                val isPage = lines.readLine().orEmpty().startsWith("GET /account/ ")
                while (!lines.readLine().isNullOrEmpty()) {
                    // The headers say nothing that we need.
                }
                client.getOutputStream().write((if (isPage) found else notFound).toByteArray())
            }
        } catch (_: java.io.IOException) {
            // Closed, or the web view gave up on one connection.
        }
    }
}
