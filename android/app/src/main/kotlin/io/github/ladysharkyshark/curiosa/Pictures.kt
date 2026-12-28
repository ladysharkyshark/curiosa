package io.github.ladysharkyshark.curiosa

import android.content.Context
import coil3.ImageLoader
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.key.Keyer
import coil3.request.crossfade
import io.github.ladysharkyshark.curiosa.core.VideoRow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.first
import okio.Buffer
import okio.FileSystem

/** A picture that the core loads. */
sealed interface Picture {
    data class Video(val site: String, val id: String) : Picture

    data class Person(val site: String, val url: String) : Picture
}

val VideoRow.picture: Picture
    get() = Picture.Video(site, id)

/** Coil draws the pictures and keeps them in memory. It has no way of its own to the network or the disk. */
fun pictureLoader(context: Context, start: StateFlow<Start>): ImageLoader =
    ImageLoader.Builder(context)
        .components {
            add(
                Keyer<Picture> { picture, _ ->
                    when (picture) {
                        is Picture.Video -> "${picture.site} ${picture.id}"
                        is Picture.Person -> "${picture.site} ${picture.url}"
                    }
                }
            )
            add(Fetcher.Factory<Picture> { picture, _, _ -> Fetcher { load(picture, start) } })
        }
        .diskCache(null)
        .crossfade(true)
        .build()

private suspend fun load(picture: Picture, start: StateFlow<Start>): SourceFetchResult {
    val core = start.filterIsInstance<Start.Ready>().first().curiosa.core
    val bytes =
        when (picture) {
            is Picture.Video -> core.thumbnail(picture.site, picture.id)
            is Picture.Person -> core.picture(picture.site, picture.url)
        }
    val source = ImageSource(Buffer().write(bytes), FileSystem.SYSTEM)
    return SourceFetchResult(source, mimeType = null, dataSource = DataSource.NETWORK)
}
