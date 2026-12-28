package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.PluginRow
import io.github.ladysharkyshark.curiosa.core.Plugins
import io.github.ladysharkyshark.curiosa.core.PluginsView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** The plugins of the sites. There is only one of these, because installing goes on without its page. */
class OpenPlugins(private val curiosa: Curiosa, private val scope: CoroutineScope) {
    private val signal = Signal()
    private val plugins: Plugins = curiosa.core.plugins(signal)
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _view = MutableStateFlow<PluginsView?>(null)
    val view: StateFlow<PluginsView?> = _view

    init {
        scope.launch(thread) {
            signal.follow {
                val before = _view.value?.sites?.map(::use)
                val now = plugins.read()
                _view.value = now
                // The lists need the new ones, and not those that are gone.
                if (before != null && before != now.sites.map(::use)) curiosa.changed()
            }
        }
    }

    private fun use(site: PluginRow) = Triple(site.id, site.version, site.works)

    private fun act(action: Plugins.() -> Unit) {
        scope.launch(thread) { plugins.action() }
    }

    /** After a setting was changed, such as that a site is off. */
    fun refresh() = signal.changed()

    fun look(repo: String, id: String) = act { look(repo, id) }

    fun install() = act { install() }

    fun cancel() = act { cancel() }

    fun update(id: String, version: UInt) = act { update(id, version) }

    fun goBack(id: String) = act { goBack(id) }

    fun remove(id: String) = act { remove(id) }

    fun addRepo(address: String) = act { addRepo(address) }

    fun removeRepo(address: String) = act { removeRepo(address) }

    fun check() {
        scope.launch(Dispatchers.IO) {
            attempt { plugins.check() }
            signal.changed()
        }
    }
}
