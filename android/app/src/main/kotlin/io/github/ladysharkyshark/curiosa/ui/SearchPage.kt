package io.github.ladysharkyshark.curiosa.ui

import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.R
import io.github.ladysharkyshark.curiosa.core.Filter
import io.github.ladysharkyshark.curiosa.core.Found
import io.github.ladysharkyshark.curiosa.kind
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.page
import io.github.ladysharkyshark.curiosa.search
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** The search field, the filters and what was found. The results replace this page if it has no words. */
@Composable
fun SearchPage(
    curiosa: Curiosa,
    page: Page.Search,
    below: PaddingValues,
    onSearch: (Page.Search) -> Unit,
    onFilter: (Page.Search) -> Unit,
    onOpen: (Page) -> Unit,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var isUnknown by remember { mutableStateOf(false) }
    val search: (String) -> Unit = { words ->
        isUnknown = false
        if ("://" in words) {
            // The address of a video or a creator.
            scope.launch {
                when (val found = curiosa.core.find(words)) {
                    is Found.Video -> curiosa.player.open(found.site, found.id)
                    is Found.Creator -> onOpen(found.person.page())
                    is Found.Niche -> onOpen(Page.Niche(found.site, found.id, found.id))
                    null -> isUnknown = true
                }
            }
        } else if (words.isNotEmpty()) onSearch(page.copy(words = words))
    }
    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().statusBarsPadding().heightIn(min = 56.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconAction(R.drawable.back, labels.back, onClick = onBack)
            SearchField(page.words, labels.searchHint, Modifier.weight(1f), onSearch = search)
        }
        if (isUnknown) Muted(labels.addressUnknown, Modifier.padding(EDGE, 8.dp))
        if (page.words.isNotEmpty()) {
            Filters(remember(page) { curiosa.core.filters(page.search()) }, page.words, onFilter)
            VideoGrid(curiosa, curiosa.list(page, page.kind()), below)
        }
    }
}

/** Asks the keyboard not to learn from it. [onChange] gets every letter, and [onSearch] what was entered. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun SearchField(
    words: String,
    hint: String,
    modifier: Modifier = Modifier,
    takesFocus: Boolean = true,
    onChange: (String) -> Unit = {},
    onSearch: ((String) -> Unit)? = null,
) {
    val field = rememberSaveable(words, saver = TextFieldState.Saver) { TextFieldState(words) }
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    val changed by rememberUpdatedState(onChange)
    if (onSearch != null && takesFocus && words.isEmpty()) LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(field) { snapshotFlow { field.text.toString() }.drop(1).collect { changed(it) } }
    Row(modifier.heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
        InterceptPlatformTextInput(
            interceptor = { request, next -> next.startInputMethod(WithoutLearning(request)) }
        ) {
            BasicTextField(
                field,
                Modifier.weight(1f).focusRequester(focus).semantics { contentDescription = hint },
                textStyle =
                    MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                onKeyboardAction = {
                    focusManager.clearFocus()
                    onSearch?.invoke(field.text.toString().trim())
                },
                lineLimits = TextFieldLineLimits.SingleLine,
                cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                decorator = { inner ->
                    Box(Modifier.padding(horizontal = 8.dp), Alignment.CenterStart) {
                        if (field.text.isEmpty()) {
                            Text(
                                hint,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                        inner()
                    }
                },
            )
        }
        if (field.text.isNotEmpty()) {
            IconAction(R.drawable.close, labels.clear) {
                field.clearText()
                focus.requestFocus()
            }
        }
    }
}

private class WithoutLearning(private val request: PlatformTextInputMethodRequest) :
    PlatformTextInputMethodRequest {
    override fun createInputConnection(outAttributes: EditorInfo): InputConnection {
        val connection = request.createInputConnection(outAttributes)
        outAttributes.imeOptions =
            outAttributes.imeOptions or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        return connection
    }
}

/** A row of filters. Each one opens its choices at the bottom. */
@Composable
private fun Filters(filters: List<Filter>, words: String, onChoose: (Page.Search) -> Unit) {
    var open by remember { mutableStateOf<String?>(null) }
    Row(
        Modifier.fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(start = EDGE, end = EDGE, bottom = 12.dp),
        Arrangement.spacedBy(6.dp),
    ) {
        for (filter in filters) {
            Column(
                Modifier.background(MaterialTheme.colorScheme.surfaceContainer)
                    .clickable(onClickLabel = labels.change) { open = filter.name }
                    .padding(horizontal = 12.dp, vertical = 7.dp)
            ) {
                Text(
                    filter.name,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
                Text(
                    filter.choices[filter.chosen.toInt()].name,
                    color =
                        if (filter.chosen == 0u) MaterialTheme.colorScheme.onSurface
                        else MaterialTheme.colorScheme.primary,
                    style = MaterialTheme.typography.titleSmall,
                )
            }
        }
    }
    if (filters.any { it.chosen != 0u }) {
        LinkButton(labels.clearFilters, Modifier.padding(start = 4.dp)) { onChoose(Page.Search(words)) }
    }
    filters.find { it.name == open }?.let { filter ->
        Sheet({ open = null }) {
            Text(
                filter.name,
                Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                style = MaterialTheme.typography.titleLarge,
            )
            filter.choices.forEachIndexed { place, choice ->
                ChoiceLine(choice.name, place.toUInt() == filter.chosen) {
                    open = null
                    onChoose(choice.search.page())
                }
            }
        }
    }
}
