package io.github.ladysharkyshark.curiosa.ui

import android.graphics.Rect
import androidx.annotation.DrawableRes
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.add
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.runtime.NavEntryDecorator
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.Start
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.logLine
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.openArrivals
import io.github.ladysharkyshark.curiosa.pageSaver
import kotlin.time.Duration.Companion.hours
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** The heights of what stays at the bottom, without Android's own bar. */
val BAR = 64.dp
val SMALL_PLAYER = 72.dp

private enum class Tab(val words: String, @param:DrawableRes val icon: Int, val page: Page) {
    Home(labels.home, R.drawable.home, Page.Home),
    Shorts(labels.shorts, R.drawable.shorts, Page.Shorts),
    Search(labels.search, R.drawable.search, Page.Search("")),
    Subscriptions(labels.subscriptions, R.drawable.subscriptions, Page.Subscriptions),
    Library(labels.library, R.drawable.library, Page.Library),
}

@Composable
fun App(starting: StateFlow<Start>, isSmallWindow: StateFlow<Boolean>, videoPlace: MutableStateFlow<Rect?>) {
    val start by starting.collectAsStateWithLifecycle()
    Surface(
        Modifier.fillMaxSize().semantics { testTagsAsResourceId = true },
        color = MaterialTheme.colorScheme.background,
    ) {
        when (val now = start) {
            Start.Loading ->
                Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            is Start.Failed ->
                Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.Center) {
                    Text(labels.cantStart, style = MaterialTheme.typography.headlineSmall)
                    Text(now.words, Modifier.padding(top = 8.dp))
                }
            is Start.Ready -> {
                val curiosa = now.curiosa
                val isLocked by curiosa.lock.isLocked.collectAsStateWithLifecycle()
                val isWindow by isSmallWindow.collectAsStateWithLifecycle()
                val isIncognito by curiosa.isIncognito.collectAsStateWithLifecycle()
                val times by curiosa.times.collectAsStateWithLifecycle()
                // The pages are the same ones after it.
                val holder = rememberSaveableStateHolder()
                val wantsWelcome by curiosa.wantsWelcome.collectAsStateWithLifecycle()
                if (wantsWelcome) WelcomePage(curiosa)
                else if (isLocked && !isWindow) LockPage(curiosa.lock)
                else
                    holder.SaveableStateProvider(times) {
                        CuriosaTheme(isIncognito) {
                            Surface(color = MaterialTheme.colorScheme.background) {
                                Pages(curiosa, isSmallWindow, videoPlace)
                            }
                        }
                    }
            }
        }
    }
}

@Composable
private fun Pages(
    curiosa: Curiosa,
    isSmallWindow: StateFlow<Boolean>,
    videoPlace: MutableStateFlow<Rect?>,
) {
    val pages = rememberSaveable(saver = pageSaver) { mutableStateListOf(Page.Home) }
    val video by curiosa.player.open.collectAsStateWithLifecycle()
    LifecycleStartEffect(curiosa) {
        curiosa.isVisible.value = true
        val checks =
            lifecycleScope.launch {
                while (true) {
                    curiosa.subscriptions.check()
                    delay(1.hours)
                }
            }
        val updates = lifecycleScope.launch { curiosa.core.runPluginUpdates() }
        onStopOrDispose {
            curiosa.isVisible.value = false
            curiosa.previews.stop()
            updates.cancel()
            checks.cancel()
        }
    }
    val open: (Page) -> Unit = {
        note(it)
        curiosa.previews.stop()
        // The same page can't be open twice, so it comes to the top.
        pages.remove(it)
        pages.add(it)
        curiosa.player.setLarge(false)
    }
    val context = LocalContext.current
    LaunchedEffect(curiosa) { curiosa.openArrivals(context, open) }
    val back: () -> Unit = { if (pages.size > 1) pages.removeAt(pages.lastIndex) }
    val below = PaddingValues(bottom = if (video == null) 16.dp else SMALL_PLAYER + 16.dp)

    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            NavDisplay(
                pages,
                // The keyboard also covers the bar below, so pages only make way for the rest of it.
                Modifier.weight(1f)
                    .consumeWindowInsets(WindowInsets.navigationBars.add(WindowInsets(bottom = BAR))),
                onBack = back,
                entryDecorators =
                    listOf(
                        rememberSaveableStateHolderNavEntryDecorator(),
                        remember(curiosa) {
                            NavEntryDecorator<Page>(onPop = curiosa::close) { it.Content() }
                        },
                    ),
                transitionSpec = { fadeIn(tween(150)) togetherWith fadeOut(tween(150)) },
                popTransitionSpec = { fadeIn(tween(150)) togetherWith fadeOut(tween(150)) },
            ) { page ->
                NavEntry(page, contentKey = page) {
                    when (page) {
                        Page.Home -> HomePage(curiosa, below, open)
                        Page.Shorts -> ShortsPage(curiosa, open)
                        Page.Subscriptions -> SubscriptionsPage(curiosa, below, open)
                        Page.Library -> LibraryPage(curiosa, below, open)
                        is Page.Playlist -> PlaylistPage(curiosa, page, below, back)
                        Page.Favorites -> FavoritesPage(curiosa, below, back)
                        Page.Downloads -> DownloadsPage(curiosa, below, back)
                        Page.History -> HistoryPage(curiosa, below, back)
                        Page.Settings -> SettingsPage(curiosa, below, open, back)
                        Page.Plugins -> PluginsPage(curiosa, below, back)
                        Page.Log -> LogPage(below, back)
                        Page.About -> AboutPage(below, open, back)
                        Page.Licenses -> LicensesPage(below, back)
                        is Page.Site -> SitePage(curiosa, page, below, open, back)
                        is Page.Login -> LoginPage(curiosa, page, below, back)
                        Page.Niches -> NichesPage(curiosa, below, open, back)
                        is Page.Niche -> NichePage(curiosa, page, below, back)
                        is Page.Creator -> CreatorPage(curiosa, page, below, back)
                        is Page.Search ->
                            SearchPage(
                                curiosa,
                                page,
                                below,
                                onSearch = {
                                    // The Search tab leads to an empty field, not to the last words.
                                    if (page.words.isEmpty()) back()
                                    open(it)
                                },
                                // Another filter is the same search, so back doesn't go through them.
                                onFilter = {
                                    back()
                                    open(it)
                                },
                                onOpen = open,
                                onBack = back,
                            )
                    }
                }
            }
            val subscriptions by curiosa.subscriptions.page.collectAsStateWithLifecycle()
            BottomBar(pages, subscriptions?.view?.new?.toInt() ?: 0) { tab ->
                // Back always leads to the start page, and from there out of the app.
                val new = if (tab == Tab.Home) listOf(Page.Home) else listOf(Page.Home, tab.page)
                if (pages.toList() != new) {
                    note(new.last())
                    pages.clear()
                    pages.addAll(new)
                }
            }
        }
        video?.let { PlayerLayer(curiosa, it, isSmallWindow, videoPlace, open) }
    }
}

/** Tells the log what someone opened, but not what they searched for or whom. */
private fun note(page: Page) {
    // The names of the classes are different in a release.
    val name =
        when (page) {
            Page.Home -> "Home"
            Page.Shorts -> "Shorts"
            Page.Subscriptions -> "Subscriptions"
            Page.Library -> "Library"
            is Page.Playlist -> "a playlist"
            Page.Favorites -> "Favorites"
            Page.Downloads -> "Downloads"
            Page.History -> "History"
            Page.Settings -> "Settings"
            Page.Plugins -> "the plugins"
            Page.Log -> "Log"
            Page.About -> "About"
            Page.Licenses -> "Licenses"
            is Page.Site -> "settings of ${page.id}"
            is Page.Login -> "login of ${page.id}"
            is Page.Search -> "Search"
            Page.Niches -> "Niches"
            is Page.Niche -> "niche on ${page.site}"
            is Page.Creator -> "creator on ${page.site}"
        }
    logLine(Level.INFO, "opens the page: $name")
}

@Composable
private fun BottomBar(pages: List<Page>, new: Int, onOpen: (Tab) -> Unit) {
    // A search is below the tab with the same name, and a creator below the one it was opened from.
    val current =
        pages.asReversed().firstNotNullOf { page ->
            when (page) {
                is Page.Search -> Tab.Search
                Page.Shorts -> Tab.Shorts
                Page.Subscriptions -> Tab.Subscriptions
                Page.Library -> Tab.Library
                Page.Home -> Tab.Home
                else -> null
            }
        }
    Row(
        Modifier.fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .navigationBarsPadding()
            .height(BAR)
    ) {
        for (tab in Tab.entries) {
            val color =
                if (tab == current) MaterialTheme.colorScheme.primary
                else MaterialTheme.colorScheme.onSurface
            Column(
                Modifier.weight(1f)
                    .height(BAR)
                    .selectable(tab == current, role = Role.Tab) { onOpen(tab) },
                Arrangement.Center,
                Alignment.CenterHorizontally,
            ) {
                BadgedBox({
                    if (tab == Tab.Subscriptions && new > 0) {
                        Badge(
                            containerColor = MaterialTheme.colorScheme.primary,
                            contentColor = MaterialTheme.colorScheme.onPrimary,
                        ) {
                            Text("$new")
                        }
                    }
                }) {
                    Icon(painterResource(tab.icon), null, Modifier.size(26.dp), color)
                }
                Text(
                    tab.words,
                    maxLines = 1,
                    color = color,
                    style =
                        if (tab == current) MaterialTheme.typography.labelLarge
                        else MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}
