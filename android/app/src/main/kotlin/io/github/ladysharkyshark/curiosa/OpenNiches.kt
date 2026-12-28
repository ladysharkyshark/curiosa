package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.NicheSearch
import io.github.ladysharkyshark.curiosa.core.NichesView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** The page where someone finds niches. */
class OpenNiches(curiosa: Curiosa, private val scope: CoroutineScope) {
    private val signal = Signal()
    private val niches: NicheSearch = curiosa.core.findNiches(signal)
    private val _page = MutableStateFlow<NichesView?>(null)
    val page: StateFlow<NichesView?> = _page

    init {
        scope.launch(Dispatchers.IO) { signal.follow { _page.value = niches.read() } }
        // Someone can follow or stop that anywhere.
        scope.launch { curiosa.changes.drop(1).collect { act { refresh() } } }
    }

    private fun act(action: NicheSearch.() -> Unit) {
        scope.launch(Dispatchers.IO) { niches.action() }
    }

    fun search(words: String) = act { search(words) }

    fun more() = act { more() }

    fun retry(site: String) = act { retry(site) }

    fun close() {
        scope.cancel()
        niches.close()
    }
}
