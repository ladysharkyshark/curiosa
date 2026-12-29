package io.github.ladysharkyshark.curiosa

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.view.ViewGroup.LayoutParams
import android.webkit.ConsoleMessage
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.net.toUri
import androidx.webkit.CookieManagerCompat
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebStorageCompat
import androidx.webkit.WebViewFeature
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.SiteCookies
import io.github.ladysharkyshark.curiosa.core.browser
import io.github.ladysharkyshark.curiosa.core.logLine
import java.io.ByteArrayInputStream
import java.io.IOException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Where someone is in the web view. */
data class WebPlace(val host: String = "", val isLoading: Boolean = true, val canGoBack: Boolean = false)

/**
 * Android's web view, for logging in to a site. It has nothing of a visit before, and afterwards everything in
 * it is deleted, because the core keeps the login.
 */
class WebLogin(private val context: Context, address: String) {
    private val _place = MutableStateFlow(WebPlace())
    val place: StateFlow<WebPlace> = _place
    val view = WebView(context)
    @Volatile private var looksLikeComputer = true
    private var isClosed = false
    private var hasOldVisit = false
    private var ownMetadata: UserAgentMetadata? = null

    init {
        // Otherwise it is as high as its content, and to the page, its window has no height at all. Then
        // everything that should fill the window is invisible.
        view.layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
        setUp()
        deleteAll { if (!isClosed) view.loadUrl(address) }
    }

    // Sites need scripts for logging in. They can't reach anything of the app.
    @SuppressLint("SetJavaScriptEnabled")
    private fun setUp() {
        val settings = view.settings
        settings.javaScriptEnabled = true
        settings.domStorageEnabled = true
        settings.allowContentAccess = false
        settings.setGeolocationEnabled(false)
        // The pages are those for computers, because that is what the core looks like.
        settings.useWideViewPort = true
        settings.loadWithOverviewMode = true
        settings.builtInZoomControls = true
        settings.displayZoomControls = false
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, true)
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) {
            ownMetadata = WebSettingsCompat.getUserAgentMetadata(settings)
        }
        val like = browser()
        settings.userAgentString = like.userAgent
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) {
            val brands =
                like.brands.map {
                    UserAgentMetadata.BrandVersion.Builder()
                        .setBrand(it.name)
                        .setMajorVersion(it.version)
                        .setFullVersion("${it.version}.0.0.0")
                        .build()
                }
            val metadata =
                UserAgentMetadata.Builder()
                    .setBrandVersionList(brands)
                    .setFullVersion("${brands.first().majorVersion}.0.0.0")
                    .setPlatform("Linux")
                    .setPlatformVersion("")
                    .setArchitecture("x86")
                    .setBitness(64)
                    .setModel("")
                    .setMobile(false)
                    .build()
            WebSettingsCompat.setUserAgentMetadata(settings, metadata)
        }
        view.webViewClient = Client()
        // Without one, some pages can't show their own small windows.
        view.webChromeClient = Chrome()
    }

    /**
     * Opens the page again as a new visitor whose browser says what it really is. A check for humans sees that
     * this isn't a computer, and refuses a browser that says otherwise, or that changes in the middle.
     */
    private fun stopLookingLikeComputer() {
        if (!looksLikeComputer || isClosed) return
        looksLikeComputer = false
        logLine(Level.INFO, "a check for humans, so the web view says what it is")
        val address = view.url ?: return
        view.stopLoading()
        view.settings.userAgentString = null
        ownMetadata?.let { WebSettingsCompat.setUserAgentMetadata(view.settings, it) }
        deleteAll {
            if (isClosed) return@deleteAll
            hasOldVisit = true
            view.loadUrl(address)
        }
    }

    fun back() = view.goBack()

    /** The cookies for these addresses, and where someone is now, because a site can lead elsewhere. */
    fun cookies(addresses: List<String>): List<SiteCookies> {
        val manager = CookieManager.getInstance()
        val all = (addresses + listOfNotNull(view.url)).distinct()
        return all.map { SiteCookies(it, CookieManagerCompat.getCookieInfo(manager, it)) }
    }

    fun close() {
        isClosed = true
        view.stopLoading()
        view.clearCache(true)
        view.destroy()
        deleteAll()
    }

    private fun deleteAll(then: () -> Unit = {}) {
        CookieManager.getInstance().removeAllCookies {
            val storage = WebStorage.getInstance()
            if (WebViewFeature.isFeatureSupported(WebViewFeature.DELETE_BROWSING_DATA)) {
                WebStorageCompat.deleteBrowsingData(storage) { then() }
            } else {
                storage.deleteAllData()
                then()
            }
        }
    }

    private inner class Client : WebViewClient() {
        /** Other apps can't take part, and nothing leaves the app. */
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
            // Checks for humans need empty frames.
            request.url.scheme != "https" && (request.isForMainFrame || request.url.scheme != "about")

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = note(true)

        override fun onPageFinished(view: WebView, url: String) {
            // Back would lead to the visit that is forgotten. Before this, clearing it does nothing.
            if (hasOldVisit) view.clearHistory()
            hasOldVisit = false
            note(false)
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) =
            _place.value.let { _place.value = it.copy(canGoBack = view.canGoBack()) }

        private fun note(isLoading: Boolean) {
            _place.value = WebPlace(view.url?.toUri()?.host.orEmpty(), isLoading, view.canGoBack())
        }

        override fun onReceivedHttpError(
            view: WebView,
            request: WebResourceRequest,
            response: WebResourceResponse,
        ) {
            if (request.isForMainFrame) {
                logLine(Level.WARNING, "the web view got ${response.statusCode} from ${request.url.host}")
            }
        }

        /** The made-up sites have no server. Their page is only in the app for the tests. */
        override fun shouldInterceptRequest(
            view: WebView,
            request: WebResourceRequest,
        ): WebResourceResponse? {
            // This is not the main thread.
            if (looksLikeComputer && request.url.host == CHECKS) {
                view.post { stopLookingLikeComputer() }
                // The check never sees the other browser.
                return WebResourceResponse("text/plain", "utf-8", ByteArrayInputStream(ByteArray(0)))
            }
            if (!request.isForMainFrame || request.url.host?.endsWith(".test") != true) return null
            return try {
                WebResourceResponse("text/html", "utf-8", context.assets.open("login.html"))
            } catch (_: IOException) {
                null
            }
        }
    }

    private inner class Chrome : WebChromeClient() {
        /** Only the number of a problem with a check, because the rest can be about someone. */
        override fun onConsoleMessage(message: ConsoleMessage): Boolean {
            val number = CHECK_PROBLEM.find(message.message())?.groupValues?.get(1)
            if (number != null) logLine(Level.WARNING, "a check for humans failed with $number")
            return true
        }
    }

    companion object {
        /** Where Cloudflare's checks come from, on any site. */
        private const val CHECKS = "challenges.cloudflare.com"
        private val CHECK_PROBLEM = Regex("""Turnstile\] Error: (\d{3,8})\b""")

        /** Old ones can't say which addresses a cookie is for, and then the login is of no use. */
        fun works() = WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)
    }
}

