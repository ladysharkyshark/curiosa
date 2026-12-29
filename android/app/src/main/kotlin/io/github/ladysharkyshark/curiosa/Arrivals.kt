package io.github.ladysharkyshark.curiosa

import android.content.Context
import android.content.Intent
import android.widget.Toast
import io.github.ladysharkyshark.curiosa.core.Found
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.logLine
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filterNotNull

/** A link from another app. */
data class Arrival(
    val text: String,
    /** From the share menu, and not because someone opened it. */
    val wasShared: Boolean,
)

fun Intent.arrival(): Arrival? {
    // Android starts the app like the last time when someone opens it from the list of recent apps.
    if (flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    return when (action) {
        Intent.ACTION_VIEW -> dataString?.let { Arrival(it, wasShared = false) }
        Intent.ACTION_SEND ->
            getCharSequenceExtra(Intent.EXTRA_TEXT)?.let { Arrival("$it", wasShared = true) }
        else -> null
    }
}

/** Opens what other apps send, but not before someone unlocked the app. */
suspend fun Curiosa.openArrivals(context: Context, onOpen: (Page) -> Unit) {
    val arrived = context.app.arrived
    arrived
        .combine(lock.isLocked) { arrival, isLocked -> arrival.takeIf { !isLocked } }
        .filterNotNull()
        .collect { arrival ->
            if (!arrived.compareAndSet(arrival, null)) return@collect
            val found = core.find(arrival.text)
            logLine(Level.INFO, "a link from another app: ${if (found == null) "unknown" else "known"}")
            when {
                found != null -> show(found, onOpen)
                arrival.wasShared -> Toast.makeText(context, labels.addressUnknown, Toast.LENGTH_LONG).show()
                // The filters in the manifest can only guess.
                else -> context.browse(arrival.text)
            }
        }
}

/** Opens what is at an address. */
fun Curiosa.show(found: Found, onOpen: (Page) -> Unit) =
    when (found) {
        is Found.Video -> player.open(found.site, found.id)
        is Found.Creator -> onOpen(found.person.page())
        is Found.Niche -> onOpen(Page.Niche(found.site, found.id, found.id))
    }
