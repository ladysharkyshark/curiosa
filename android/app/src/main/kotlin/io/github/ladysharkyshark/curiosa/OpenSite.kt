package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.Problem
import io.github.ladysharkyshark.curiosa.core.SettingEntry
import io.github.ladysharkyshark.curiosa.core.SiteCookies
import io.github.ladysharkyshark.curiosa.core.SitePage
import io.github.ladysharkyshark.curiosa.core.SiteView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** The page of a site in the settings. It is also there while someone logs in on another page. */
class OpenSite(private val curiosa: Curiosa, site: String, private val scope: CoroutineScope) {
    private val signal = Signal()
    private val page: SitePage = curiosa.core.sitePage(site, signal)
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _view = MutableStateFlow(page.read())
    val view: StateFlow<SiteView> = _view

    init {
        scope.launch(thread) {
            signal.follow {
                val before = _view.value
                val now = page.read()
                _view.value = now
                curiosa.plugins.refresh()
                val sameAccount = before.account.loggedIn == now.account.loggedIn
                // The site can show something else now.
                if (!sameAccount || before.settings != now.settings) curiosa.changed()
                if (before.account.copied == null && now.account.copied != null) curiosa.subscribed(true)
            }
        }
    }

    private fun act(onProblem: (String) -> Unit = {}, action: SitePage.() -> Unit) {
        scope.launch(thread) {
            try {
                page.action()
            } catch (problem: Problem) {
                onProblem(problem.message.orEmpty())
            }
        }
    }

    /** Gives back what is wrong with it, or `null`. */
    fun change(id: String, entry: SettingEntry, onDone: (String?) -> Unit) =
        act(onDone) {
            change(id, entry)
            onDone(null)
        }

    fun sendWatched(on: Boolean) = act { sendWatched(on) }

    fun sendLikes(on: Boolean) = act {
        sendLikes(on)
        curiosa.changed()
    }

    fun sendSubscriptions(on: Boolean) = act { sendSubscriptions(on) }

    fun copySubscriptions() = act { copySubscriptions() }

    fun logIn(cookies: List<SiteCookies>) = act { logIn(cookies) }

    fun logInWithToken(token: String) = act { logInWithToken(token) }

    fun logOut() = act { logOut() }

    fun close() {
        scope.cancel()
        page.close()
    }
}
