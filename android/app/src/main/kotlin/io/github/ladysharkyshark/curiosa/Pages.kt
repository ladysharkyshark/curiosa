package io.github.ladysharkyshark.curiosa

import android.os.Parcelable
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.toMutableStateList
import io.github.ladysharkyshark.curiosa.core.ListKind
import io.github.ladysharkyshark.curiosa.core.NicheRow
import io.github.ladysharkyshark.curiosa.core.Person
import io.github.ladysharkyshark.curiosa.core.SearchFor
import kotlinx.parcelize.Parcelize

/** A page that someone can open. Android keeps these while the app is closed. */
sealed interface Page : Parcelable {
    @Parcelize data object Home : Page

    @Parcelize data object Shorts : Page

    @Parcelize data object Subscriptions : Page

    /** Playlists, history and downloads. */
    @Parcelize data object Library : Page

    @Parcelize data object History : Page

    @Parcelize data object Downloads : Page

    @Parcelize data object Favorites : Page

    @Parcelize data class Playlist(val id: Long) : Page

    @Parcelize data object Settings : Page

    @Parcelize data object Plugins : Page

    @Parcelize data object Log : Page

    @Parcelize data object About : Page

    @Parcelize data object Licenses : Page

    @Parcelize data class Site(val id: String) : Page

    @Parcelize data class Login(val id: String) : Page

    @Parcelize
    data class Search(
        val words: String,
        val sort: Int = 0,
        val length: Int = 0,
        val uploaded: Int = 0,
        val quality: Int = 0,
        val site: String? = null,
    ) : Page

    /** Where someone finds niches. */
    @Parcelize data object Niches : Page

    @Parcelize data class Niche(val site: String, val id: String, val name: String) : Page

    @Parcelize data class Creator(val site: String, val id: String, val name: String) : Page
}

fun SearchFor.page() =
    Page.Search(words, sort.toInt(), length.toInt(), uploaded.toInt(), quality.toInt(), site)

fun Page.Search.search() =
    SearchFor(words, sort.toUByte(), length.toUByte(), uploaded.toUByte(), quality.toUByte(), site)

fun Page.Search.kind() = ListKind.Search(search())

fun Page.Creator.kind() = ListKind.Creator(Person(site, id, name))

fun Page.Niche.kind() = ListKind.Niche(site, id, name)

fun NicheRow.page() = Page.Niche(site, id, name)

fun Person.page() = Page.Creator(site, id, name)

/** The open pages, the visible one at the end. */
val pageSaver =
    listSaver<MutableList<Page>, Page>(save = { it.toList() }, restore = { it.toMutableStateList() })
