package io.github.ladysharkyshark.curiosa

import io.github.ladysharkyshark.curiosa.core.Core
import io.github.ladysharkyshark.curiosa.core.Folders
import io.github.ladysharkyshark.curiosa.core.ListKind
import io.github.ladysharkyshark.curiosa.core.Problem
import io.github.ladysharkyshark.curiosa.core.ProblemKind
import io.github.ladysharkyshark.curiosa.core.SearchFor
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The core behind its Kotlin side, with the made-up sites. */
class CoreTest {
    @get:Rule val folder = TemporaryFolder()
    private lateinit var core: Core

    @Before
    fun open() = runBlocking {
        val plugins = folder.newFolder("plugins")
        val data = folder.newFolder("data")
        val code = folder.newFolder("code")
        core = Core.open(Folders(data.path, code.path, plugins.path), emptyList())
    }

    @After fun close() = core.close()

    /** Reads a list like a page does, until its first videos are there. */
    private suspend fun read(kind: ListKind): ListPage {
        val signal = Signal()
        val list = core.list(kind, signal)
        val pages = Channel<ListPage>(Channel.UNLIMITED)
        var page: ListPage? = null
        return withTimeout(20.seconds) {
            val job = launch {
                signal.follow {
                    val view = list.read()
                    val rows = page?.rows.orEmpty().take(view.same.toInt()) + view.rows
                    page = ListPage(rows, view).also { pages.send(it) }
                }
            }
            var last = pages.receive()
            while (last.rows.isEmpty() || !last.view.loaded) last = pages.receive()
            job.cancel()
            list.close()
            last
        }
    }

    @Test
    fun aListHasVideosOfAllSites() = runBlocking {
        val page = read(ListKind.Recommended)
        assertEquals(setOf("alpha", "beta"), page.rows.map { it.site }.toSet())
    }

    /** Every call has to reach the core, also while others wait. */
    @Test
    fun aCancelledCallEnds() = runBlocking<Unit> {
        repeat(20) {
            assertThrows(TimeoutCancellationException::class.java) {
                runBlocking { withTimeout(20.milliseconds) { core.picture("alpha", "made-up/slow") } }
            }
        }
        withTimeout(20.seconds) { assertTrue(core.picture("alpha", "made-up/1").isNotEmpty()) }
    }

    @Test
    fun anErrorHasItsType() = runBlocking {
        val problem = runCatching { core.picture("alpha", "made-up/missing") }.exceptionOrNull()
        assertTrue("$problem", problem is Problem.Site && problem.kind == ProblemKind.GONE)
    }

    /** A mistake in the core must not end the app. */
    @Test
    fun aPanicIsAnException() = runBlocking {
        val problem = runCatching { core.picture("alpha", "made-up/panic") }.exceptionOrNull()
        assertTrue("$problem", problem is Exception)
        assertTrue(core.picture("alpha", "made-up/1").isNotEmpty())
    }

    @Test
    fun aPanicOfOneSiteLeavesTheOthers() = runBlocking {
        val search = SearchFor("panic", 0u, 0u, 0u, 0u, null)
        val page = read(ListKind.Search(search))
        assertEquals(setOf("beta"), page.rows.map { it.site }.toSet())
        assertEquals(1, page.view.above.size + page.view.below.size)
    }
}
