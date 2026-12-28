package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.NewRow
import io.github.ladysharkyshark.curiosa.core.Subscriptions
import io.github.ladysharkyshark.curiosa.core.SubscriptionsView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

class SubscriptionsPage(val rows: List<NewRow>, val view: SubscriptionsView)

/** Whom someone follows, and their new videos. It is always there, because the bar shows the number. */
class OpenSubscriptions(curiosa: Curiosa, private val scope: CoroutineScope) {
    private val signal = Signal()
    private val subscriptions: Subscriptions = curiosa.core.subscriptions(signal)
    private val thread = Dispatchers.IO.limitedParallelism(1)
    private val _page = MutableStateFlow<SubscriptionsPage?>(null)
    val page: StateFlow<SubscriptionsPage?> = _page

    init {
        scope.launch(thread) {
            signal.follow {
                val before = _page.value
                val view = subscriptions.read()
                _page.value = SubscriptionsPage(before?.rows.orEmpty().take(view.same.toInt()) + view.rows, view)
                if (before != null && before.view.finds != view.finds) curiosa.changed()
            }
        }
        scope.launch { curiosa.changes.collect { act { refresh() } } }
    }

    private fun act(action: Subscriptions.() -> Unit) {
        scope.launch(thread) { attempt { subscriptions.action() } }
    }

    fun more() = act { more() }

    fun markAllSeen() = act { markAllSeen() }

    /** Looks for new videos of those that were not checked for long. */
    fun check() = act { check() }

    /** The same for someone who wants to see them now. */
    fun checkNow() = act { checkNow() }
}
