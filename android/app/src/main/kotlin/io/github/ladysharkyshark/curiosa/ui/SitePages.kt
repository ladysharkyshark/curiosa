package io.github.ladysharkyshark.curiosa.ui

import android.Manifest
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicSecureTextField
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.ladysharkyshark.curiosa.Curiosa
import io.github.ladysharkyshark.curiosa.OpenSite
import io.github.ladysharkyshark.curiosa.Page
import io.github.ladysharkyshark.curiosa.WebLogin
import io.github.ladysharkyshark.curiosa.browse
import io.github.ladysharkyshark.curiosa.core.LoginWay
import io.github.ladysharkyshark.curiosa.core.SettingControl
import io.github.ladysharkyshark.curiosa.core.SettingEntry
import io.github.ladysharkyshark.curiosa.core.SettingRow
import io.github.ladysharkyshark.curiosa.core.Share
import io.github.ladysharkyshark.curiosa.core.SiteSwitch
import io.github.ladysharkyshark.curiosa.core.SiteView
import io.github.ladysharkyshark.curiosa.labels
import io.github.ladysharkyshark.curiosa.needsLocalNetwork
import kotlinx.coroutines.launch

fun nameOf(share: Share) =
    when (share) {
        Share.LESS -> labels.shareLess
        Share.NORMAL -> labels.shareNormal
        Share.MORE -> labels.shareMore
    }

/** What someone can change about a site, and their account there. */
@Composable
fun SitePage(
    curiosa: Curiosa,
    page: Page.Site,
    below: PaddingValues,
    onOpen: (Page) -> Unit,
    onBack: () -> Unit,
) {
    val site = remember(page) { curiosa.site(page.id) }
    val view by site.view.collectAsStateWithLifecycle()
    var settings by remember { mutableStateOf(curiosa.core.settings()) }
    var choosesShare by remember { mutableStateOf(false) }
    val row = settings.sites.find { it.id == page.id }
    val change = { new: SiteSwitch ->
        settings = settings.copy(sites = settings.sites.map { if (it.id == new.id) new else it })
        curiosa.changeSettings(settings)
    }
    Column(Modifier.fillMaxSize()) {
        TopBar(view.name, onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(below).imePadding()) {
            IncognitoBanner(curiosa, details = labels.incognitoSite)
            if (view.settings.isNotEmpty()) Heading(labels.settings)
            for (setting in view.settings) SettingView(site, setting)
            row?.let {
                Heading(labels.account)
                Account(site, view) { onOpen(Page.Login(page.id)) }
                Heading(labels.inLists)
                SwitchLine(labels.showItsVideos, labels.showItsVideosDetails, it.on) { on ->
                    change(it.copy(on = on))
                }
                if (it.on) {
                    Line(view.videosFrom, nameOf(it.share)) { choosesShare = true }
                }
            }
            val plugins by curiosa.plugins.view.collectAsStateWithLifecycle()
            plugins?.let { now ->
                now.sites.find { it.id == page.id }?.let { PluginPart(curiosa, now, it, onBack) }
            }
        }
    }
    if (choosesShare && row != null) {
        Sheet({ choosesShare = false }) {
            Muted(labels.videosFromDetails, Modifier.padding(24.dp, 0.dp, 24.dp, 8.dp))
            for (share in Share.entries) {
                ChoiceLine(nameOf(share), share == row.share) {
                    choosesShare = false
                    change(row.copy(share = share))
                }
            }
        }
    }
}

@Composable
private fun SettingView(site: OpenSite, setting: SettingRow) {
    var problem by remember { mutableStateOf<String?>(null) }
    val change = { entry: SettingEntry -> site.change(setting.id, entry) { problem = it } }
    val details = setting.details.ifEmpty { null }
    when (val control = setting.control) {
        is SettingControl.Switch ->
            SwitchLine(setting.name, details, control.on) { change(SettingEntry.Switch(it)) }
        is SettingControl.Choice -> {
            var isOpen by remember { mutableStateOf(false) }
            Line(setting.name, listOfNotNull(control.chosen, details).joinToString("\n")) { isOpen = true }
            if (isOpen) {
                Sheet({ isOpen = false }) {
                    for (option in control.options) {
                        ChoiceLine(option.name, option.name == control.chosen) {
                            isOpen = false
                            change(SettingEntry.Choice(option.id))
                        }
                    }
                }
            }
        }
        is SettingControl.Field -> {
            val scope = rememberCoroutineScope()
            var waiting by remember { mutableStateOf<String?>(null) }
            // Whatever the answer is, the address is saved. Without the permission, the site can't be reached.
            val ask =
                rememberLauncherForActivityResult(RequestPermission()) {
                    waiting?.let { change(SettingEntry.Words(it)) }
                    waiting = null
                }
            val field = remember(control.words) { TextFieldState(control.words) }
            Column(Modifier.padding(horizontal = EDGE, vertical = 8.dp)) {
                Text(setting.name, style = MaterialTheme.typography.bodyLarge)
                details?.let { Muted(it) }
                val keyboard =
                    when {
                        control.digits -> KeyboardType.Number
                        control.server -> KeyboardType.Uri
                        else -> KeyboardType.Text
                    }
                val isChanged = field.text.toString() != control.words
                Entry(field, setting.name, if (control.server) "https://" else "", keyboard, labels.save, isChanged) {
                    val words = field.text.toString()
                    if (!control.server) change(SettingEntry.Words(words))
                    else
                        scope.launch {
                            if (needsLocalNetwork(words)) {
                                waiting = words
                                ask.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
                            } else change(SettingEntry.Words(words))
                        }
                }
                if (isChanged) control.note?.let { Muted(it) }
            }
        }
    }
    problem?.let { Warning(it) }
}

@Composable
private fun Account(site: OpenSite, view: SiteView, onLogIn: () -> Unit) {
    val context = LocalContext.current
    val account = view.account
    Column(Modifier.padding(horizontal = EDGE, vertical = 8.dp)) {
        Text(account.words, style = MaterialTheme.typography.bodyLarge)
    }
    account.problem?.let { Warning(it) }
    when (val way = account.way.takeIf { !account.busy }) {
        is LoginWay.Web ->
            if (WebLogin.works()) {
                BigButton(labels.logIn, Modifier.padding(EDGE, 4.dp), onClick = onLogIn)
            } else {
                Warning(labels.webviewTooOld)
            }
        is LoginWay.Token -> {
            val token = remember { TextFieldState() }
            Column(Modifier.padding(horizontal = EDGE)) {
                BigButton(labels.makeToken, isMain = false) { context.browse(way.address) }
                Entry(token, labels.token, labels.pasteToken, KeyboardType.Password, labels.logIn, token.text.isNotBlank()) {
                    site.logInWithToken(token.text.toString())
                    token.clearText()
                }
            }
        }
        null ->
            if (account.loggedIn) {
                BigButton(labels.logOut, Modifier.padding(EDGE, 4.dp), isMain = false, onClick = site::logOut)
            }
    }
    if (account.canCopy && !account.busy) {
        BigButton(labels.copySubscriptions, Modifier.padding(EDGE, 4.dp), isMain = false, onClick = site::copySubscriptions)
    }
    account.copied?.let { Text(it, Modifier.padding(EDGE, 4.dp), style = MaterialTheme.typography.bodyLarge) }
    account.sendsLikes?.let {
        SwitchLine(view.tellLikes, view.tellLikesDetails, it, site::sendLikes)
    }
    account.sendsSubscriptions?.let {
        SwitchLine(view.tellSubscriptions, labels.sendSubscriptionsDetails, it, site::sendSubscriptions)
    }
    account.sendsWatched?.let {
        SwitchLine(view.tellWatched, view.tellWatchedDetails, it, site::sendWatched)
    }
    account.kept?.let { Muted(it, Modifier.padding(EDGE, 8.dp)) }
}

@Composable
fun Warning(words: String) {
    Text(
        words,
        Modifier.padding(horizontal = EDGE, vertical = 4.dp),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyLarge,
    )
}

/** A field for one line, with a button that is there when it can be used. */
@Composable
fun Entry(
    field: TextFieldState,
    name: String,
    hint: String,
    keyboard: KeyboardType,
    button: String,
    canUse: Boolean,
    onUse: () -> Unit,
) {
    val style = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface)
    // Without the focus, Enter on a keyboard would press the first button of the page, which goes back.
    val screenKeyboard = LocalSoftwareKeyboardController.current
    val use = {
        screenKeyboard?.hide()
        onUse()
    }
    val cursor = SolidColor(MaterialTheme.colorScheme.primary)
    val options = KeyboardOptions(keyboardType = keyboard, imeAction = ImeAction.Done, autoCorrectEnabled = false)
    Row(
        Modifier.padding(top = 8.dp)
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val shape = Modifier.weight(1f).semantics { contentDescription = name }
        val decorate: @Composable (@Composable () -> Unit) -> Unit = { inner ->
            Box(Modifier.padding(12.dp), Alignment.CenterStart) {
                if (field.text.isEmpty()) {
                    Text(hint, color = MaterialTheme.colorScheme.onSurfaceVariant, style = style)
                }
                inner()
            }
        }
        if (keyboard == KeyboardType.Password) {
            BasicSecureTextField(
                field,
                shape,
                textStyle = style,
                keyboardOptions = options,
                onKeyboardAction = { if (canUse) use() },
                cursorBrush = cursor,
                decorator = decorate,
            )
        } else {
            BasicTextField(
                field,
                shape,
                textStyle = style,
                keyboardOptions = options,
                onKeyboardAction = { if (canUse) use() },
                lineLimits = TextFieldLineLimits.SingleLine,
                cursorBrush = cursor,
                decorator = decorate,
            )
        }
        if (canUse) BigButton(button, onClick = use)
    }
}

/** The site's own page in a web view, until someone says that they are logged in. */
@Composable
fun LoginPage(curiosa: Curiosa, page: Page.Login, below: PaddingValues, onBack: () -> Unit) {
    val context = LocalContext.current
    val site = remember(page) { curiosa.site(page.id) }
    val view by site.view.collectAsStateWithLifecycle()
    val account = view.account
    val way = remember { account.way as? LoginWay.Web }
    if (way == null || account.loggedIn) {
        LaunchedEffect(Unit) { onBack() }
        return
    }
    val web = remember { WebLogin(context, way.address) }
    DisposableEffect(web) { onDispose { web.close() } }
    val place by web.place.collectAsStateWithLifecycle()
    var wasAsked by remember { mutableStateOf(false) }
    BackHandler(place.canGoBack) { web.back() }
    Column(Modifier.fillMaxSize().imePadding()) {
        // Someone types a password here, so they see whose page it is.
        TopBar(place.host.ifEmpty { view.name }, onBack)
        if (place.isLoading) LinearProgressIndicator(Modifier.fillMaxWidth())
        AndroidView({ web.view }, Modifier.weight(1f).fillMaxWidth())
        Column(Modifier.padding(below)) {
            account.problem?.takeIf { wasAsked }?.let { Warning(it) }
            Muted(
                if (account.busy) account.words
                else labels.logInAbove,
                Modifier.padding(EDGE, 8.dp),
            )
            BigButton(labels.imLoggedIn, Modifier.fillMaxWidth().padding(horizontal = EDGE)) {
                wasAsked = true
                if (!account.busy) site.logIn(web.cookies(way.cookiesOf))
            }
        }
    }
}
