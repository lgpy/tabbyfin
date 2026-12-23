package io.github.lgpy.tabbyfin

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalUriHandler
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
import io.github.lgpy.tabbyfin.bridge.NoticeDoes
import io.github.lgpy.tabbyfin.bridge.SessionEvent
import io.github.lgpy.tabbyfin.pages.AccountSheet
import io.github.lgpy.tabbyfin.pages.DownloadsPage
import io.github.lgpy.tabbyfin.pages.FavoritesPage
import io.github.lgpy.tabbyfin.pages.FolderPage
import io.github.lgpy.tabbyfin.pages.HomePage
import io.github.lgpy.tabbyfin.pages.ItemPage
import io.github.lgpy.tabbyfin.pages.LibraryPage
import io.github.lgpy.tabbyfin.pages.PersonPage
import io.github.lgpy.tabbyfin.pages.PlayerPage
import io.github.lgpy.tabbyfin.pages.SearchPage
import io.github.lgpy.tabbyfin.pages.SettingsPage
import io.github.lgpy.tabbyfin.pages.SignInPage
import io.github.lgpy.tabbyfin.ui.Button
import io.github.lgpy.tabbyfin.ui.Face
import io.github.lgpy.tabbyfin.ui.Kind
import io.github.lgpy.tabbyfin.ui.Loading
import io.github.lgpy.tabbyfin.ui.Mascot
import io.github.lgpy.tabbyfin.ui.Message
import io.github.lgpy.tabbyfin.ui.Notices
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.look

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val accounts = (application as TabbyfinApp).accounts
        setContent {
            Themed { App(accounts) }
        }
    }
}

@Composable
private fun App(accounts: Accounts) {
    val standing by accounts.standing.collectAsStateWithLifecycle()
    Box(Modifier.fillMaxSize().background(look.backdrop)) {
        when (val now = standing) {
            is Standing.Restoring -> Loading()
            is Standing.SignedOut -> SignInPage(accounts, now)
            is Standing.Unreachable -> Message(now.problem) {
                Button(stringResource(R.string.widget_retry), { accounts.restore(now.account) })
                Button(stringResource(R.string.login_use_another_server), { accounts.signInAgain() }, kind = Kind.Quiet)
            }
            is Standing.SignedIn -> SignedIn(accounts, now.signed)
        }
    }
}

@Composable
private fun SignedIn(accounts: Accounts, signed: Signed) {
    val navigator = remember(signed) { Navigator() }
    var libraries by remember(signed) { mutableStateOf(emptyList<LibraryInfo>()) }
    var account by remember { mutableStateOf(false) }
    val playing by signed.playing.collectAsStateWithLifecycle()
    CompositionLocalProvider(LocalSigned provides signed, LocalNavigator provides navigator) {
        // From Home, Back is the system's: it leaves the app.
        BackHandler(!navigator.atRoot || navigator.tab != Route.Home) { navigator.back() }
        LaunchedEffect(playing == null) { navigator.player = playing != null }
        Frame(navigator, libraries, { account = true }) {
            Pages(navigator) { route -> Page(route) { libraries = it } }
        }
        if (account) AccountSheet(accounts) { account = false }
        if (navigator.player) PlayerPage()
        Notices(signed)
    }
}

/** The page of a route. */
@Composable
private fun Page(route: Route, onLibraries: (List<LibraryInfo>) -> Unit) {
    when (route) {
        Route.Home -> HomePage(onLibraries)
        is Route.LibraryTab -> LibraryPage(route.library)
        is Route.Folder -> FolderPage(route.id, route.name)
        Route.Favorites -> FavoritesPage()
        Route.Search -> SearchPage()
        is Route.Person -> PersonPage(route.id)
        is Route.Item -> ItemPage(route.id)
        Route.Downloads -> DownloadsPage()
        is Route.Settings -> SettingsPage(route.section)
    }
}
