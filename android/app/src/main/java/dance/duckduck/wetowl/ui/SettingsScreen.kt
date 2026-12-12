package dance.duckduck.wetowl.ui

import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Delete
import dance.duckduck.wetowl.core.DataPrefs
import dance.duckduck.wetowl.player.STREAMED_BYTES
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.SensorDoor

import dance.duckduck.wetowl.core.storage

import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Group
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.OfflinePin
import androidx.compose.material.icons.rounded.Interests
import androidx.compose.material.icons.rounded.AdminPanelSettings
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material.icons.rounded.Equalizer
import androidx.compose.material.icons.rounded.Receipt
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import dance.duckduck.wetowl.core.meFull
import dance.duckduck.wetowl.core.accounts
import dance.duckduck.wetowl.core.checkUpdate
import dance.duckduck.wetowl.core.clearAvatar
import dance.duckduck.wetowl.core.setAvatar
import dance.duckduck.wetowl.core.changePassword
import dance.duckduck.wetowl.ui.theme.*
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Wallpaper
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.BuildConfig
import dance.duckduck.wetowl.core.Accent
import dance.duckduck.wetowl.ui.theme.accentColor

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    val user by store.user.collectAsState()
    val accent by store.prefs.accent.collectAsState()
    val context = androidx.compose.ui.platform.LocalContext.current
    var me by remember { mutableStateOf<dance.duckduck.wetowl.core.Me?>(null) }
    var admin by remember { mutableStateOf(false) }
    var storage by remember { mutableStateOf<dance.duckduck.wetowl.core.Storage?>(null) }
    val update by store.updater.available.collectAsState()
    val checked by store.updater.checked.collectAsState()
    val checkFailed by store.updater.failed.collectAsState()
    val fetched by store.updater.ready.collectAsState()
    val fetching by store.updater.progress.collectAsState()
    var passwording by remember { mutableStateOf(false) }
    var devicesOpen by remember { mutableStateOf(false) }
    var doorOpen by remember { mutableStateOf(false) }
    val here by store.offline.onPhone.collectAsState()
    val bytes by store.offline.bytes.collectAsState()
    LaunchedEffect(Unit) {
        runCatching { me = store.api.meFull() }
        runCatching { admin = store.api.accounts().first }
        if (admin) runCatching { storage = store.api.storage() }
        store.updater.check()
    }
    val pickAvatar = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) store.launch {
            val b = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            } ?: return@launch
            store.api.setAvatar(b); me = store.api.meFull()
        }
    }
    if (devicesOpen) DevicesSheet { devicesOpen = false }
    if (doorOpen) store.door?.let { DoorDialog(it) { doorOpen = false } }
    if (passwording) PasswordDialog("Change password") { pw ->
        passwording = false
        if (pw != null) store.launch { store.api.changePassword(pw); store.playback.notes.tryEmit("Password changed") }
    }
    val choices = Accent.entries.filter { it != Accent.WALLPAPER || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S }

    Column(Modifier.verticalScroll(rememberScrollState()).statusBarsPadding().padding(bottom = bottom.calculateBottomPadding())) {
        Row(Modifier.padding(start = 4.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = go::back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
            Text("Settings", style = MaterialTheme.typography.titleLarge)
        }
        SectionLabel("Account")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column(Modifier.padding(18.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.clip(CircleShape).clickable {
                        pickAvatar.launch(androidx.activity.result.PickVisualMediaRequest(
                            androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly))
                    }) {
                        Avatar(user ?: "", me?.avatarVersion?.let { v -> "/users/${me?.userId}/avatar?v=$v" }, 56.dp)
                    }
                    Spacer(Modifier.width(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(user ?: "", style = MaterialTheme.typography.titleMedium)
                        Text(listOfNotNull(me?.score?.let { "$it records heard through" }, me?.device).joinToString(" · "),
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(store.prefs.server, style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.outline)
                    }
                }
                Row(Modifier.padding(top = 8.dp)) {
                    TextButton(onClick = { passwording = true }) { Text("Change password") }
                    if (me?.avatarVersion != null) TextButton(onClick = {
                        store.launch { store.api.clearAvatar(); me = store.api.meFull() }
                    }) { Text("Remove picture") }
                }
                TextButton(onClick = { store.signOut() }) {
                    Icon(Icons.AutoMirrored.Rounded.Logout, null, Modifier.size(18.dp))
                    Text("  Sign out")
                }
            }
        }
        SectionLabel("Your house")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column(Modifier.padding(vertical = 6.dp)) {
                PlaceRow(Icons.Rounded.Link, "Services", "Spotify, YouTube, SoundCloud and more") { go.open("services") }
                PlaceRow(Icons.Rounded.Group, "People", "Who else listens here, and their jams") { go.open("people") }
                PlaceRow(Icons.Rounded.Devices, "Devices", "Where the music plays") { devicesOpen = true }
                PlaceRow(Icons.Rounded.CloudDownload, "Downloads", "What the house is fetching") { go.open("downloads") }
                PlaceRow(Icons.Rounded.OfflinePin, "On this phone", "${here.size} songs kept · ${humanBytes(bytes)}") { go.open("offline") }
                PlaceRow(Icons.Rounded.Interests, "Genres and follows", "What comes into Discover") { go.open("follows") }
                if (admin) PlaceRow(Icons.Rounded.AdminPanelSettings, "Accounts and invites",
                    storage?.let { st -> listOfNotNull("%,d songs".format(st.ready),
                        st.failed.takeIf { it > 0 }?.let { "$it failed" }, humanBytes(st.bytes)).joinToString(" · ") }
                        ?: "Run the house") { go.open("accounts") }
            }
        }
        SectionLabel("This app")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column(Modifier.padding(vertical = 6.dp)) {
                val u = update
                when {
                    u != null && fetched != null -> PlaceRow(Icons.Rounded.SystemUpdate, "Install ${u.versionName}",
                        u.notes ?: "Fetched and ready: one tap here, one on Android's own dialog") { store.updater.install(context) }
                    u != null -> PlaceRow(Icons.Rounded.SystemUpdate, "Fetching ${u.versionName}",
                        fetching?.let { "${(it * 100).toInt()}% here" } ?: "Starting…") { store.updater.check() }
                    checkFailed != null -> PlaceRow(Icons.Rounded.SystemUpdate, "Couldn't check for updates",
                        "${BuildConfig.VERSION_NAME} here; $checkFailed. Tap to try again") { store.updater.check() }
                    else -> PlaceRow(Icons.Rounded.SystemUpdate, "Up to date",
                        if (checked) "${BuildConfig.VERSION_NAME} is the newest" else "Looking…") { store.updater.check() }
                }
                store.door?.let { door ->
                    val doorState by door.state.collectAsState()
                    val doorOn by door.on.collectAsState()
                    PlaceRow(Icons.Rounded.SensorDoor, "Fetch songs through this phone",
                        remember(doorState, doorOn) { door.line(doorState) }) { doorOpen = true }
                }
                PlaceRow(Icons.Rounded.MusicNote, "Now playing", "The seek bar, the record, the covers") { go.open("settings/player") }
                PlaceRow(Icons.Rounded.Equalizer, "Equalizer", "Bands, curves and bass, for this player") { go.open("equalizer") }
                PlaceRow(Icons.Rounded.Receipt, "Playback log", "What the player did, to send when it misbehaves") { go.open("playback-log") }
            }
        }
        SectionLabel("Data")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column {
                DataSection()
            }
        }
        SectionLabel("Queue rows")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column {
            ChoiceList("queue_rows", "roomy", listOf(
                "roomy" to ("Roomy" to "A big cover, room around each song"),
                "compact" to ("Compact" to "More songs on the screen"),
                "dense" to ("Dense" to "As many as fit, the covers small"),
            ))
            LiveSwitch("song_lengths", "Song lengths", "How long each song is, at the end of its row in queues and playlists",
                default = false)
            }
        }
        SectionLabel("Swiping a song right")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            ChoiceList(SWIPE_RIGHT, "after_last", listOf(
                "after_last" to ("After the last one added" to "A run of songs builds up in the order they were swiped"),
                "next" to ("Next" to "Straight after the song playing"),
            ))
        }
        SectionLabel("Choosing a queue")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            ChoiceList("queue_picker", "row", listOf(
                "row" to ("A row of pills" to "Every queue side by side, swiped through"),
                "list" to ("A list that opens" to "The queue shown, and every queue under it when tapped"),
            ))
        }
        SectionLabel("Colour")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column(Modifier.padding(16.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    for (a in choices) {
                        val on = a == accent
                        Box(Modifier.size(40.dp).clip(CircleShape).clickable { store.prefs.setAccent(a) }
                            .then(if (on) Modifier.picked(circle = true) else Modifier),
                            contentAlignment = Alignment.Center) {
                            if (a == Accent.WALLPAPER) Icon(Icons.Rounded.Wallpaper, a.label, Modifier.size(22.dp),
                                tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                            else if (a == Accent.COVER) Icon(Icons.Rounded.Album, a.label, Modifier.size(22.dp),
                                tint = if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                            else Box(Modifier.size(26.dp).clip(CircleShape).background(accentColor(a)),
                                contentAlignment = Alignment.Center) {
                                if (on) Icon(Icons.Rounded.Check, a.label, tint = Color(0xFF111215), modifier = Modifier.size(16.dp))
                            }
                        }
                    }
                }
                Text(when (accent) {
                    Accent.WALLPAPER -> "Wallpaper — the colour of your phone (Material You)"
                    Accent.COVER -> "Cover — the colour of the song playing, changing with it"
                    else -> accent.label
                },
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 12.dp))
            }
        }
        Text("WetOwl for Android ${BuildConfig.VERSION_NAME} · ${BuildConfig.BUILD_STAMP}",
            style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.outline,
            modifier = Modifier.fillMaxWidth().padding(24.dp))
    }
}

@Composable
private fun PlaceRow(icon: androidx.compose.ui.graphics.vector.ImageVector, title: String, sub: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 18.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** A new password, typed twice. */
@Composable
fun PasswordDialog(title: String, onDone: (String?) -> Unit) {
    var a by remember { mutableStateOf("") }
    var b by remember { mutableStateOf("") }
    androidx.compose.material3.AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                androidx.compose.material3.OutlinedTextField(a, { a = it }, label = { Text("New password") }, singleLine = true,
                    visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation())
                androidx.compose.material3.OutlinedTextField(b, { b = it }, label = { Text("Again") }, singleLine = true,
                    visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation(),
                    isError = b.isNotEmpty() && a != b)
            }
        },
        confirmButton = { TextButton(enabled = a.length >= 8 && a == b, onClick = { onDone(a) }) { Text("Change") } },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text("Cancel") } },
    )
}

/** The door's switches, and what it is for. */
@Composable
private fun DoorDialog(door: dance.duckduck.wetowl.door.Door, onDone: () -> Unit) {
    val on by door.on.collectAsState()
    val data by door.mobileData.collectAsState()
    val state by door.state.collectAsState()
    val network by door.network.collectAsState()
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onDone,
        title = { Text("Fetch songs through this phone") },
        text = {
            Column {
                Text("YouTube only gives songs to a home or a phone connection, never to the server. With this on, " +
                    "a song you play that the house doesn't have yet is asked for through this phone, so it arrives " +
                    "with no computer switched on. Usually the phone then fetches it itself (about 4 MB), plays it " +
                    "straight away and hands the house its copy.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(Modifier.fillMaxWidth().padding(top = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("On", style = MaterialTheme.typography.titleSmall)
                        Text(door.line(state), style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    androidx.compose.material3.Switch(on, { door.set(on = it) })
                }
                Row(Modifier.fillMaxWidth().padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Also on mobile data", style = MaterialTheme.typography.titleSmall)
                        Text(if (data) "Away from Wi-Fi, a song can come through your data plan."
                            else "Away from Wi-Fi, songs wait for a computer or for Wi-Fi.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    androidx.compose.material3.Switch(data, { door.set(mobileData = it) }, enabled = on)
                }
                val through = door.tunnel.bytes.get() + door.puller.bytes.get()
                Text(listOf(
                    when (network) { "wifi" -> "On Wi-Fi"; "cellular" -> "On mobile data"; "ethernet" -> "On a cable"
                        "none" -> "No connection"; else -> "Connection unknown" },
                    "${door.puller.pulled.get()} fetched here",
                    "${humanBytes(through)} through this phone",
                ).joinToString(" · "), style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.outline, modifier = Modifier.padding(top = 14.dp))
            }
        },
        confirmButton = { androidx.compose.material3.TextButton(onClick = onDone) { Text("Done") } },
    )
}

/** How much data the app spends: the lighter copy, downloads on Wi-Fi, streamed songs kept. */
@Composable
private fun DataSection() {
    val store = LocalStore.current
    val metered by store.network.metered.collectAsState()
    val streamed by store.offline.streamedBytes.collectAsState()
    var clearing by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { store.offline.countStreamed() }
    ChoiceList(DataPrefs.SAVER, DataPrefs.SAVER_DEFAULT, listOf(
        "normal" to ("Normal" to "Every song as the house has it"),
        "mobile" to ("Data saver on mobile data" to
            "A lighter copy (96 kbps) away from Wi-Fi" + if (metered) " — on now" else ""),
        "always" to ("Always data saver" to "The lighter copy on Wi-Fi too"),
    ))
    LiveSwitch(DataPrefs.WIFI_ONLY, "Download on Wi-Fi only", "Songs kept on this phone wait for Wi-Fi, never your data plan")
    LiveSwitch(DataPrefs.KEEP_STREAMED, "Keep streamed songs", "Played again, a song comes from the phone, not the house (up to ${humanBytes(STREAMED_BYTES)})")
    PlaceRow(Icons.Rounded.Delete, "Clear streamed songs",
        "${humanBytes(streamed)} here. Kept songs stay") { clearing = true }
    if (clearing) Confirm("Clear streamed songs?", "Songs kept from playing are deleted from this phone, with lyrics and peaks. " +
        "Songs kept on purpose stay.", "Clear") { yes ->
        clearing = false
        if (yes) store.launch { store.offline.clearStreamed(); store.api.clearAnswers() }
    }
}

/** A setting that takes effect as it is switched, wherever it is shown. */
@Composable
internal fun LiveSwitch(key: String, title: String, sub: String, default: Boolean = true) {
    val store = LocalStore.current
    val on by store.prefs.liveFlag(key, default).collectAsState()
    Row(Modifier.fillMaxWidth().clickable { store.prefs.setLiveFlag(key, !on) }.padding(horizontal = 18.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleSmall)
            Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        androidx.compose.material3.Switch(on, { store.prefs.setLiveFlag(key, it) })
    }
}
