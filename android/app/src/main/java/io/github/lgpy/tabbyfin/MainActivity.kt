package io.github.lgpy.tabbyfin

import io.github.lgpy.tabbyfin.ui.isTv
import io.github.lgpy.tabbyfin.ui.TvScroll
import io.github.lgpy.tabbyfin.ui.LocalTv
import io.github.lgpy.tabbyfin.ui.NoIndication
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.LocalIndication
import android.Manifest
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.lgpy.tabbyfin.bridge.LibraryInfo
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
import io.github.lgpy.tabbyfin.pages.account.RestoringPage
import io.github.lgpy.tabbyfin.pages.account.UnreachablePage
import io.github.lgpy.tabbyfin.system.LocalInPicture
import io.github.lgpy.tabbyfin.system.LocalPictureInPicture
import io.github.lgpy.tabbyfin.system.PictureInPicture
import io.github.lgpy.tabbyfin.system.PlaybackService
import io.github.lgpy.tabbyfin.ui.Notices
import io.github.lgpy.tabbyfin.ui.Themed
import io.github.lgpy.tabbyfin.ui.darkTheme
import io.github.lgpy.tabbyfin.ui.look
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** How long the app is out of sight before what it shows is asked for again. */
private const val STALE = 60_000L

@OptIn(ExperimentalFoundationApi::class)
class MainActivity : ComponentActivity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watching: Job? = null
    private lateinit var pip: PictureInPicture
    private var askedNotifications = false

    /** When the app went out of sight, by the clock that runs on while the phone sleeps. */
    private var leftAt: Long? = null

    private val notifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) { }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        val accounts = (application as TabbyfinApp).accounts
        pip = PictureInPicture(this, accounts)
        pip.start()
        // Back at Home leaves the app in the background rather than closing it, so music, a
        // cast and downloads carry on; a page's own BackHandler takes its presses first.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                moveTaskToBack(true)
            }
        })
        scope.launch {
            accounts.standing.collect { standing ->
                watching?.cancel()
                val signed = (standing as? Standing.SignedIn)?.signed ?: return@collect
                watching = launch {
                    signed.playing.collect { playing ->
                        if (playing != null) askNotifications()
                    }
                }
            }
        }
        val television = isTv(this)
        setContent {
            val inPicture by pip.inPicture.collectAsStateWithLifecycle()
            val dark = television || darkTheme()
            // Turning the phone puts the system's own choice back.
            val screen = LocalConfiguration.current
            LaunchedEffect(dark, screen) {
                val bars = WindowCompat.getInsetsController(window, window.decorView)
                bars.isAppearanceLightStatusBars = !dark
                bars.isAppearanceLightNavigationBars = !dark
            }
            CompositionLocalProvider(
                LocalInPicture provides inPicture,
                LocalPictureInPicture provides pip,
                LocalTv provides television,
                LocalIndication provides if (television) NoIndication else LocalIndication.current,
                LocalBringIntoViewSpec provides if (television) TvScroll else LocalBringIntoViewSpec.current,
            ) {
                Themed { App(accounts) }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        (application as TabbyfinApp).onScreen = true
        val signed = ((application as TabbyfinApp).accounts.standing.value as? Standing.SignedIn)?.signed
        if (signed?.playing?.value != null) PlaybackService.start(this)
        // While something plays, its end asks for the pages again.
        val away = leftAt?.let { SystemClock.elapsedRealtime() - it } ?: 0
        if (away >= STALE && signed?.playing?.value == null) signed?.cameBack()
    }

    override fun onStop() {
        super.onStop()
        (application as TabbyfinApp).onScreen = false
        leftAt = SystemClock.elapsedRealtime()
        pip.onHidden()
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        pip.onUserLeaveHint()
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        pip.onModeChanged(isInPictureInPictureMode)
    }

    private fun askNotifications() {
        // A television has nowhere to show them.
        if (askedNotifications || isTv(this) || Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
        askedNotifications = true
        notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    override fun onDestroy() {
        watching?.cancel()
        scope.cancel()
        pip.stop()
        super.onDestroy()
    }
}

@Composable
private fun App(accounts: Accounts) {
    val standing by accounts.standing.collectAsStateWithLifecycle()
    Box(Modifier.fillMaxSize().background(look.backdrop)) {
        when (val now = standing) {
            is Standing.Restoring -> RestoringPage()
            is Standing.SignedOut -> SignInPage(accounts, now)
            is Standing.Unreachable -> UnreachablePage(accounts, now)
            is Standing.SignedIn -> SignedIn(accounts, now.signed)
        }
    }
}

@Composable
private fun SignedIn(accounts: Accounts, signed: Signed) {
    val navigator = remember(signed) { Navigator(signed.offline) }
    var libraries by remember(signed) { mutableStateOf(emptyList<LibraryInfo>()) }
    var account by remember { mutableStateOf(false) }
    val playing by signed.playing.collectAsStateWithLifecycle()
    CompositionLocalProvider(LocalSigned provides signed, LocalNavigator provides navigator) {
        // From Home, Back is the system's: it leaves the app.
        BackHandler(navigator.goesBack) { navigator.back() }
        LaunchedEffect(playing == null) { navigator.player = playing != null }
        // The player covers the page, which a screen reader then has nothing to do with.
        Box(if (navigator.player) Modifier.clearAndSetSemantics {} else Modifier) {
            Frame(navigator, libraries, { account = true }) {
                Pages(navigator) { route -> Page(route) { libraries = it } }
            }
        }
        if (account) AccountSheet(accounts) { account = false }
        if (navigator.player) PlayerPage()
        Notices(signed) { navigator.open(Route.Downloads) }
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
