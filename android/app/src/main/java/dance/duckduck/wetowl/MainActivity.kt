package dance.duckduck.wetowl

import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.map
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideInHorizontally
import dance.duckduck.wetowl.ui.theme.glassEdge
import dance.duckduck.wetowl.ui.theme.*
import android.Manifest
import android.content.ComponentName
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Group
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import androidx.lifecycle.lifecycleScope
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import dance.duckduck.wetowl.player.PlaybackService
import dance.duckduck.wetowl.ui.*
import dance.duckduck.wetowl.ui.ArtistScreen
import dance.duckduck.wetowl.ui.Go
import dance.duckduck.wetowl.ui.HomeScreen
import dance.duckduck.wetowl.ui.LibraryScreen
import dance.duckduck.wetowl.ui.LocalGo
import dance.duckduck.wetowl.ui.LocalStore
import dance.duckduck.wetowl.ui.LoginScreen
import dance.duckduck.wetowl.ui.MiniPlayer
import dance.duckduck.wetowl.ui.NowPlayingScreen
import dance.duckduck.wetowl.ui.PlaylistScreen
import dance.duckduck.wetowl.ui.QueueScreen
import dance.duckduck.wetowl.ui.SearchScreen
import dance.duckduck.wetowl.ui.SettingsScreen
import dance.duckduck.wetowl.ui.theme.WetOwlTheme
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private var controller: com.google.common.util.concurrent.ListenableFuture<MediaController>? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        super.onCreate(savedInstanceState)
        val store = (application as WetOwlApp).store
        takeShare(intent)
        if (Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        setContent {
            val accent by store.prefs.accent.collectAsState()
            val cover = if (accent == dance.duckduck.wetowl.core.Accent.COVER) dance.duckduck.wetowl.ui.rememberCoverSeed(store) else null
            WetOwlTheme(accent, cover) {
                CompositionLocalProvider(LocalStore provides store) { Root() }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        takeShare(intent)
    }

    private fun takeShare(intent: Intent?) {
        if (intent?.action != Intent.ACTION_SEND) return
        val text = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim()?.takeIf { it.isNotEmpty() } ?: return
        (application as WetOwlApp).store.shared.tryEmit(text)
    }

    override fun onStart() {
        super.onStart()
        // Connecting is what starts the service: from then on the music has a
        // notification and keeps playing with the app in the background.
        controller = MediaController.Builder(this, SessionToken(this, ComponentName(this, PlaybackService::class.java)))
            .buildAsync()
        (application as WetOwlApp).store.playback.refresh()
    }

    override fun onStop() {
        controller?.let { MediaController.releaseFuture(it) }
        controller = null
        super.onStop()
    }
}

internal enum class Tab(val route: String, val label: String, val icon: ImageVector) {
    HOME("home", "Home", Icons.Rounded.Home),
    DISCOVER("discover", "Discover", Icons.Rounded.Explore),
    // What plays next, one thumb away from anywhere — the player included.
    QUEUE("queue", "Queue", Icons.AutoMirrored.Rounded.QueueMusic),
    SEARCH("search", "Search", Icons.Rounded.Search),
    LIBRARY("library", "Library", Icons.Rounded.LibraryMusic),
    // Everybody else on the house, and what they are playing right now.
    PEOPLE("people", "People", Icons.Rounded.Group),
}

@Composable
internal fun Root() {
    val store = LocalStore.current
    val user by store.user.collectAsState()
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        if (user == null) LoginScreen() else Shell()
    }
}

@Composable
internal fun Shell() {
    val store = LocalStore.current
    val nav = rememberNavController()
    val context = androidx.compose.ui.platform.LocalContext.current
    var playerOpen by rememberSaveable { mutableStateOf(false) }
    // The tab in use: what a page opened from it belongs to, and what a second tap resets.
    var currentTab by rememberSaveable { mutableStateOf(Tab.HOME) }
    val now by store.playback.now.collectAsState()
    val snacks = remember { SnackbarHostState() }
    LaunchedEffect(Unit) {
        if (java.io.File(context.filesDir, CRASH_FILE).let { it.exists() && it.lastModified() > System.currentTimeMillis() - 10 * 60_000 }) {
            kotlinx.coroutines.delay(1200)
            store.playback.notes.tryEmit("WetOwl closed on its own last time — Settings › Playback log has what happened")
        }
    }
    // A word about what just happened: up under the status bar, out of the way of the
    // player and the lists, gone in under two seconds, and a newer one replaces it at once.
    LaunchedEffect(Unit) {
        kotlinx.coroutines.flow.merge(
            store.playback.notes,
            store.reactions.map { (who, emoji) -> "$emoji  $who likes what you are playing" },
        ).collectLatest { msg ->
            kotlinx.coroutines.withTimeoutOrNull(1800) {
                snacks.showSnackbar(msg, duration = androidx.compose.material3.SnackbarDuration.Indefinite)
            }
        }
    }

    val go = remember(nav) {
        object : Go {
            // Every way of going somewhere gets out of the player on the way: a song's menu opened
            // from the player went to the artist behind it, where nobody could see it.
            override fun artist(name: String, act: String?) {
                playerOpen = false
                nav.navigate("artist?name=${Uri.encode(name)}" + (act?.let { "&act=${Uri.encode(it)}" } ?: ""))
            }
            override fun album(name: String?, artist: String?, remoteId: String?) {
                playerOpen = false
                nav.navigate("album?name=${Uri.encode(name ?: "")}&artist=${Uri.encode(artist ?: "")}&rid=${Uri.encode(remoteId ?: "")}")
            }
            override fun playlist(id: Int) { playerOpen = false; nav.navigate("playlist/$id") }
            override fun queue() {
                playerOpen = false
                currentTab = Tab.QUEUE
                nav.navigate("queue") { popUpTo("home") { saveState = true }; launchSingleTop = true; restoreState = true }
            }
            override fun settings() = nav.navigate("settings") { launchSingleTop = true }
            override fun back() { nav.popBackStack() }
            // Going somewhere from inside the player gets out of the player on the way.
            override fun open(route: String) { playerOpen = false; nav.navigate(route) { launchSingleTop = true } }
            override fun web(url: String) {
                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
            }
        }
    }

    LaunchedEffect(Unit) { store.shared.collect { text -> store.shared.resetReplayCache(); openShared(store, go, text) } }
    val entry by nav.currentBackStackEntryAsState()
    val route = entry?.destination?.route ?: "home"
    val hasPlayer = now.track != null
    val navInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    // What floats over the bottom of every page: the tab bar, and the mini player on it.
    val overlay = navInset + 76.dp + (if (hasPlayer) 78.dp else 0.dp)
    val bottom = PaddingValues(bottom = overlay + 8.dp)

    CompositionLocalProvider(LocalGo provides go) {
        Box(Modifier.fillMaxSize()) {
            // Quick and quiet: a page comes in with a short fade and a nudge from the side it
            // is going to, and goes with a shorter fade. Long cross-fades read as lag.
            NavHost(nav, startDestination = "home", modifier = Modifier.fillMaxSize(),
                // The old page is gone before the new one shows, so the two are never drawn
                // over each other; both quick enough that it reads as a cut, softened.
                enterTransition = { fadeIn(tween(130, delayMillis = 70, easing = LinearOutSlowInEasing)) },
                exitTransition = { fadeOut(tween(70)) },
                popEnterTransition = { fadeIn(tween(130, delayMillis = 70, easing = LinearOutSlowInEasing)) },
                popExitTransition = { fadeOut(tween(70)) },
            ) {
                composable("home") { HomeScreen(bottom) }
                composable("search?q={q}", listOf(navArgument("q") { type = NavType.StringType; defaultValue = "" })) {
                    SearchScreen(bottom, it.arguments?.getString("q") ?: "")
                }
                composable("library") { LibraryScreen(bottom) }
                composable("settings") { SettingsScreen(bottom) }
                composable("settings/player") { PlayerSettingsScreen(bottom) }
                composable("queue") { QueueScreen(overlay) }
                composable("playlist/{id}", listOf(navArgument("id") { type = NavType.IntType })) {
                    PlaylistScreen(it.arguments?.getInt("id") ?: 0, bottom)
                }
                composable("folder/{id}", listOf(navArgument("id") { type = NavType.IntType })) {
                    FolderScreen(it.arguments?.getInt("id") ?: 0, bottom)
                }
                composable("smart/{id}") { SmartListScreen(it.arguments?.getString("id") ?: "", bottom) }
                composable("history") { HistoryScreen(bottom) }
                composable("similar/{id}?title={title}", listOf(
                    navArgument("id") { type = NavType.IntType },
                    navArgument("title") { type = NavType.StringType; defaultValue = "" },
                )) { SimilarScreen(it.arguments?.getInt("id") ?: 0, it.arguments?.getString("title") ?: "", bottom) }
                composable("discover") { DiscoverScreen(bottom) }
                composable("cards") { CardsScreen(bottom) }
                composable("equalizer") { EqualizerScreen(bottom) }
                composable("playback-log") { PlaybackLogScreen(bottom) }
                composable("downloads") { HouseDownloadsScreen(bottom) }
                composable("offline") { OfflineScreen(bottom) }
                composable("people") { PeopleScreen(bottom) }
                composable("services") { ServicesScreen(bottom) }
                composable("accounts") { AccountsScreen(bottom) }
                composable("service/{provider}") { ServicePlaylistsScreen(it.arguments?.getString("provider") ?: "", bottom) }
                composable("unmatched/{id}", listOf(navArgument("id") { type = NavType.IntType })) {
                    UnmatchedScreen(it.arguments?.getInt("id") ?: 0, bottom)
                }
                composable("person/{id}", listOf(navArgument("id") { type = NavType.IntType })) {
                    PersonScreen(it.arguments?.getInt("id") ?: 0, bottom)
                }
                composable("made/{slug}") { MadeListScreen(it.arguments?.getString("slug") ?: "", bottom) }
                composable("genres") { GenresScreen(bottom) }
                composable("follows") { FollowsScreen(bottom) }
                composable("bandcamp?url={url}&name={name}", listOf(
                    navArgument("url") { type = NavType.StringType; defaultValue = "" },
                    navArgument("name") { type = NavType.StringType; defaultValue = "" },
                )) { BandcampBandScreen(it.arguments?.getString("url") ?: "", it.arguments?.getString("name") ?: "", bottom) }
                composable("bandcamp-record?url={url}", listOf(
                    navArgument("url") { type = NavType.StringType; defaultValue = "" },
                )) { BandcampRecordScreen(it.arguments?.getString("url") ?: "", bottom) }
                composable("found-album?place={place}&id={id}&kind={kind}", listOf(
                    navArgument("place") { type = NavType.StringType; defaultValue = "" },
                    navArgument("id") { type = NavType.StringType; defaultValue = "" },
                    navArgument("kind") { type = NavType.StringType; defaultValue = "album" },
                )) { FoundAlbumScreen(it.arguments?.getString("place") ?: "", it.arguments?.getString("id") ?: "", bottom,
                    kind = it.arguments?.getString("kind") ?: "album") }
                composable("stats") { StatsScreen(bottom) }
                composable("notforme") { NotForMeScreen(bottom) }
                composable("artist?name={name}&act={act}", listOf(
                    navArgument("name") { type = NavType.StringType; defaultValue = "" },
                    navArgument("act") { type = NavType.StringType; nullable = true; defaultValue = null },
                )) {
                    Box {
                        ArtistScreen(it.arguments?.getString("name") ?: "", it.arguments?.getString("act"), bottom)
                        FloatingTop()
                    }
                }
                composable("album?name={name}&artist={artist}&rid={rid}", listOf(
                    navArgument("name") { type = NavType.StringType; defaultValue = "" },
                    navArgument("artist") { type = NavType.StringType; defaultValue = "" },
                    navArgument("rid") { type = NavType.StringType; defaultValue = "" },
                )) {
                    val a = it.arguments
                    Box {
                        AlbumScreen(a?.getString("name")?.ifEmpty { null }, a?.getString("artist")?.ifEmpty { null },
                            a?.getString("rid")?.ifEmpty { null }, bottom)
                        FloatingTop()
                    }
                }
            }

            AnimatedVisibility(
                playerOpen && hasPlayer,
                enter = slideInVertically(tween(260, easing = FastOutSlowInEasing)) { it } + fadeIn(tween(140)),
                exit = slideOutVertically(tween(210, easing = FastOutLinearInEasing)) { it } + fadeOut(tween(160)),
            ) {
                BackHandler { playerOpen = false }
                Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
                    NowPlayingScreen(onClose = { playerOpen = false }, onQueue = { go.queue() }, bottom = navInset + 72.dp)
                }
            }

            // The bottom: a fade so lists slide under softly, the mini player, the tabs.
            Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth()) {
                if (!playerOpen) Box(Modifier.fillMaxWidth().height(28.dp).background(Brush.verticalGradient(
                    listOf(Color.Transparent, MaterialTheme.colorScheme.background))))
                Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).navigationBarsPadding()) {
                    val picking = store.selection.collectAsState().value.isNotEmpty()
                    if (picking) SelectionBar()
                    else if (hasPlayer && !playerOpen) dance.duckduck.wetowl.ui.theme.Wave { wave ->
                        MiniPlayer(onOpen = { playerOpen = true }, modifier = wave.padding(bottom = 10.dp))
                    }
                    dance.duckduck.wetowl.ui.theme.Wave { wave -> TabBar(route, currentTab, wave) { tab ->
                        val again = !playerOpen && currentTab == tab
                        playerOpen = false
                        currentTab = tab
                        if (again) {
                            // The tab showing, tapped again: back to its start, as it first was —
                            // the top of it, no search typed, the first of its sections.
                            nav.navigate(tab.route) {
                                popUpTo("home") { inclusive = tab == Tab.HOME; saveState = false }
                                launchSingleTop = false
                                restoreState = false
                            }
                        } else nav.navigate(tab.route) {
                            popUpTo("home") { saveState = true }
                            launchSingleTop = true
                            restoreState = true
                        }
                    } }
                }
            }

            val reachable by store.events.reachable.collectAsState()
            // Said only once it has lasted: coming back to the app, the old line is found dead
            // and a new one is up a moment later, and that moment is not worth a red banner.
            var down by remember { mutableStateOf(false) }
            LaunchedEffect(reachable) {
                if (reachable) down = false else { kotlinx.coroutines.delay(3000); down = true }
            }
            AnimatedVisibility(down, modifier = Modifier.align(Alignment.TopCenter),
                enter = slideInVertically { -it } + fadeIn(), exit = slideOutVertically { -it } + fadeOut()) {
                Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.errorContainer).statusBarsPadding()
                    .clickable { go.open("offline") }.padding(horizontal = 18.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Text("Can't reach the house — what is kept on the phone still plays",
                        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onErrorContainer)
                }
            }

            SnackbarHost(snacks, Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = 6.dp)) { data ->
                Text(data.visuals.message, style = MaterialTheme.typography.labelLarge, maxLines = 2,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    color = MaterialTheme.colorScheme.inverseOnSurface,
                    modifier = Modifier.padding(horizontal = 32.dp).clip(RoundedCornerShape(50))
                        .background(MaterialTheme.colorScheme.inverseSurface.copy(alpha = 0.94f))
                        .padding(horizontal = 16.dp, vertical = 8.dp))
            }

        }
    }
}

/**
 * The tabs, each a word under its icon; the chosen one a lit well pressed into a raised bar.
 * The well is one thing that slides from tab to tab, rather than one per tab that blinks.
 */
@Composable
internal fun TabBar(route: String, current: Tab, modifier: Modifier = Modifier, onTab: (Tab) -> Unit) {
    val gap = 2.dp
    val count = Tab.entries.size
    androidx.compose.foundation.layout.BoxWithConstraints(
        modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 8.dp).height(64.dp)
            .tonal(corner = 24.dp).padding(5.dp),
    ) {
        val width = (maxWidth - gap * (count - 1)) / count
        val index = Tab.entries.indexOf(current)
        val x by androidx.compose.animation.core.animateDpAsState(
            (width + gap) * index,
            androidx.compose.animation.core.spring(dampingRatio = 0.78f, stiffness = 520f), label = "tab")
        Box(Modifier.offset { androidx.compose.ui.unit.IntOffset(x.roundToPx(), 0) }
            .width(width).height(54.dp).picked(corner = 18.dp))
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap)) {
            for (tab in Tab.entries) {
                val on = tab == current
                val tint by androidx.compose.animation.animateColorAsState(
                    if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant, label = "tint")
                Column(
                    Modifier.weight(1f).fillMaxWidth().height(54.dp)
                        .clip(RoundedCornerShape(18.dp))
                        // No ripple: the well sliding over is the answer to the tap, and a
                        // flash on top of it only blinked.
                        .clickable(interactionSource = null, indication = null, role = androidx.compose.ui.semantics.Role.Tab) { onTab(tab) },
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Icon(tab.icon, tab.label, tint = tint, modifier = Modifier.size(22.dp))
                    // Said once, by the icon: the word under it is for the eye.
                    Text(tab.label, style = MaterialTheme.typography.labelSmall, color = tint, maxLines = 1,
                        modifier = Modifier.padding(top = 2.dp).clearAndSetSemantics {})
                }
            }
        }
    }
}


private val YT = Regex("""(?:youtube\.com/(?:watch\?(?:.*&)?v=|shorts/)|youtu\.be/)([A-Za-z0-9_-]{11})""")

/** Something shared into the app: a YouTube link plays, a Bandcamp page opens, anything else is searched for. */
internal fun openShared(store: Store, go: Go, text: String) {
    val url = Regex("""https?://\S+""").find(text)?.value
    val yt = url?.let { YT.find(it)?.groupValues?.get(1) }
    when {
        yt != null -> store.launch {
            val t = store.api.resolve(dance.duckduck.wetowl.core.RemoteHit(yt, text.substringBefore("http").trim()
                .ifBlank { "Shared from YouTube" }, emptyList(), null, null, null))
            store.play(listOf(t), 0, "Shared")
            store.playback.notes.tryEmit("Fetching what was shared — it plays as soon as it is here")
        }
        url != null && "bandcamp.com" in url && ("/album/" in url || "/track/" in url) ->
            go.open("bandcamp-record?url=${Uri.encode(url)}")
        url != null && "bandcamp.com" in url -> go.open("bandcamp?url=${Uri.encode(url)}&name=")
        else -> go.open("search?q=${Uri.encode(url ?: text)}")
    }
}
