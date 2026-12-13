package dance.duckduck.wetowl.ui

import dance.duckduck.wetowl.ui.theme.tonal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.Person
import dance.duckduck.wetowl.core.PersonPage
import dance.duckduck.wetowl.core.Playlist
import dance.duckduck.wetowl.core.REACTIONS
import dance.duckduck.wetowl.core.RunningJam
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.agoWords
import dance.duckduck.wetowl.core.people
import dance.duckduck.wetowl.core.person
import dance.duckduck.wetowl.core.react
import dance.duckduck.wetowl.core.runningJams
import dance.duckduck.wetowl.core.theirLibrary
import dance.duckduck.wetowl.core.theirPlaylists
import kotlinx.coroutines.delay

/**
 * The house: who else listens here and what they are up to. What is happening now comes
 * first — who has something on, the jams you could walk into, the nods sent your way —
 * then everybody, with when they were last about.
 */
@Composable
fun PeopleScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    var list by remember { mutableStateOf<List<Person>?>(null) }
    var jams by remember { mutableStateOf<List<RunningJam>>(emptyList()) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var jamOpen by remember { mutableStateOf(false) }
    val nods by store.nods.collectAsState()
    // Read again every half minute while it is on screen: it is a page about now. Only
    // while the app is in front: see rememberInFront.
    val inFront = rememberInFront()
    LaunchedEffect(attempt) {
        while (true) {
            inFront()
            try { list = store.api.people(); error = null } catch (e: ApiError) { if (list == null) error = e.message }
            runCatching { jams = store.api.runningJams() }
            delay(30_000)
        }
    }
    val l = list
    LazyColumn(contentPadding = bottom, modifier = Modifier.fillMaxSize()) {
        item {
            Row(Modifier.statusBarsPadding().padding(start = 20.dp, end = 8.dp, top = 16.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("People", style = MaterialTheme.typography.headlineLarge)
                    l?.let { p ->
                        val on = p.count { it.playingNow && !it.isYou }
                        Text(listOf("${p.size} on this house", if (on > 0) "$on listening now" else null)
                            .filterNotNull().joinToString(" · "),
                            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                IconButton(onClick = { jamOpen = true }) { Icon(Icons.Rounded.Groups, "Listen together") }
                IconButton(onClick = { attempt++ }) { Icon(Icons.Rounded.Refresh, "Look again") }
            }
        }
        when {
            l == null -> item { if (error != null) ErrorRetry(error!!, { attempt++ }) else Loading() }
            else -> {
                val playing = l.filter { it.playingNow && it.playing != null && !it.isYou }
                if (playing.isNotEmpty()) {
                    item { SectionLabel("On now") }
                    item {
                        LazyRow(contentPadding = PaddingValues(horizontal = 18.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            items(playing, key = { "on${it.id}" }) { p -> OnNowCard(p) }
                        }
                    }
                }
                val open = jams
                if (open.isNotEmpty()) {
                    item { SectionLabel("Jams going") }
                    items(open, key = { "j${it.id}" }) { j -> JamRow(j) }
                }
                if (nods.isNotEmpty()) {
                    item { SectionLabel("Nods for you") { TextButton(onClick = { store.nods.value = emptyList() }) { Text("Clear") } } }
                    items(nods.take(5), key = { "n${it.at}" }) { n -> NodRow(n) }
                }
                item { SectionLabel("Everyone") }
                items(l.sortedWith(compareByDescending<Person> { it.playingNow }.thenByDescending { it.online }
                    .thenBy { it.isYou }.thenBy { it.name.lowercase() }), key = { "p${it.id}" }) { p -> PersonRow(p) }
            }
        }
    }
    if (jamOpen) JamSheet { jamOpen = false }
}

/** Somebody with something on: its cover, them in the corner of it, and a way to hear it too. */
@Composable
private fun OnNowCard(p: Person) {
    val store = LocalStore.current
    val go = LocalGo.current
    val t = p.playing ?: return
    Column(Modifier.width(150.dp).clickable { go.open("person/${p.id}") }) {
        Box {
            TrackArt(t, 150.dp, corner = 18.dp, small = false)
            Box(Modifier.align(Alignment.BottomStart).padding(8.dp)) { Avatar(p.name, p.avatar, 36.dp, online = true) }
            Box(Modifier.align(Alignment.BottomEnd).padding(8.dp).size(36.dp).clip(CircleShape)
                .background(MaterialTheme.colorScheme.primary)
                .clickable { store.play(listOf(t), 0, "With ${p.name}") }, contentAlignment = Alignment.Center) {
                Icon(Icons.Rounded.PlayArrow, "Play it here too", tint = MaterialTheme.colorScheme.onPrimary)
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(p.name, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary, maxLines = 1)
        Text(t.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(t.artistLine, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (p.jamCode != null) TextButton(onClick = { store.launch { store.jams.join(p.jamCode); go.queue() } },
            contentPadding = PaddingValues(0.dp)) { Text("Join their jam") }
    }
}

/** A jam going: whose, how many, what is on; a way in. */
@Composable
private fun JamRow(j: RunningJam) {
    val store = LocalStore.current
    val go = LocalGo.current
    Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp).tonal(corner = 20.dp).padding(12.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(44.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center) { Icon(Icons.Rounded.Groups, null, tint = MaterialTheme.colorScheme.primary) }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text("${j.host}'s jam", style = MaterialTheme.typography.titleSmall)
            Text(listOfNotNull("${j.listening} listening", j.playing?.let { "playing $it" + (j.by?.let { b -> " · $b" } ?: "") })
                .joinToString(" · "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (j.joined) Text("You're in", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
        else FilledTonalButton(onClick = { store.launch { store.jams.join(j.code); go.queue() } }) { Text("Join") }
    }
}

/** A nod sent your way: who, which, when — and one back. */
@Composable
private fun NodRow(n: dance.duckduck.wetowl.Store.Nod) {
    val store = LocalStore.current
    var sent by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(n.emoji, fontSize = 26.sp, modifier = Modifier.width(40.dp))
        Column(Modifier.weight(1f)) {
            Text("${n.from} liked what you were playing", style = MaterialTheme.typography.bodyMedium)
            val min = (System.currentTimeMillis() - n.at) / 60_000
            Text(if (min < 1) "just now" else "$min min ago", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        n.fromId?.let { id ->
            TextButton(enabled = !sent, onClick = {
                sent = true
                store.launch { store.api.react(id, n.emoji, null); store.playback.notes.tryEmit("Sent ${n.emoji} back to ${n.from}") }
            }) { Text(if (sent) "Sent" else "Nod back") }
        }
    }
}

/** Somebody, quietly: who, what they have on or when they were last about, how much they keep. */
@Composable
private fun PersonRow(p: Person) {
    val store = LocalStore.current
    val go = LocalGo.current
    val scheme = MaterialTheme.colorScheme
    Row(Modifier.fillMaxWidth().clickable { go.open("person/${p.id}") }.padding(horizontal = 18.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Avatar(p.name, p.avatar, 48.dp, online = p.online || p.playingNow)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(p.name, style = MaterialTheme.typography.titleSmall)
                if (p.isYou) Text("YOU", style = dance.duckduck.wetowl.ui.theme.Kicker, color = scheme.primary,
                    modifier = Modifier.padding(start = 8.dp))
            }
            val t = p.playing
            Text(when {
                t != null && p.playingNow -> "Playing ${t.name} · ${t.artistLine}"
                t != null -> "Last played ${t.name}" + (agoWords(p.playingAt)?.let { " · $it" } ?: "")
                else -> listOfNotNull(agoWords(p.lastSeen)?.let { "Seen $it" }, "${p.songs} songs", "${p.playlists} playlists")
                    .joinToString(" · ")
            }, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                color = if (p.playingNow) scheme.primary else scheme.onSurfaceVariant)
        }
        if (p.jamCode != null && !p.isYou) FilledTonalButton(onClick = {
            store.launch { store.jams.join(p.jamCode); go.queue() }
        }) { Text("Join") }
    }
}

/**
 * One person: who they are and how long they have been here, what they have on right
 * now, a nod to send, and what they played lately, their playlists, their library.
 */
@Composable
fun PersonScreen(id: Int, bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    var p by remember { mutableStateOf<PersonPage?>(null) }
    var live by remember { mutableStateOf<Person?>(null) }
    var lists by remember { mutableStateOf<List<Playlist>>(emptyList()) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var tab by remember { mutableIntStateOf(0) }
    LaunchedEffect(id, attempt) {
        try { p = store.api.person(id); error = null } catch (e: ApiError) { error = e.message }
        runCatching { lists = store.api.theirPlaylists(id) }
        runCatching { live = store.api.people().firstOrNull { it.id == id } }
    }
    val them = p
    val scheme = MaterialTheme.colorScheme
    LazyColumn(contentPadding = bottom, modifier = Modifier.fillMaxSize()) {
        item {
            Row(Modifier.statusBarsPadding().padding(start = 4.dp, top = 4.dp)) {
                IconButton(onClick = go::back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
            }
        }
        if (them == null) { item { if (error != null) ErrorRetry(error!!, { attempt++ }) else Loading() }; return@LazyColumn }
        val you = live?.isYou == true
        item {
            Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Avatar(them.name, them.avatar, 104.dp, online = live?.online == true || live?.playingNow == true)
                Spacer(Modifier.height(12.dp))
                Text(them.name, style = MaterialTheme.typography.headlineMedium)
                Text(listOfNotNull(
                    them.since?.take(7)?.let { "Here since ${monthYear(it)}" },
                    live?.lastSeen?.let { agoWords(it) }?.let { "seen $it" },
                ).joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                Spacer(Modifier.height(16.dp))
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                    Stat("%,d".format(them.songs), "songs")
                    Stat("%,d".format(them.playlists), "playlists")
                    Stat("%,d".format(them.played), "plays")
                }
            }
        }
        live?.takeIf { it.playing != null }?.let { l -> item { PlayingNowCard(l) } }
        if (!you) item {
            Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text("Send ${them.name} a nod", style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
                Row {
                    REACTIONS.forEach { e ->
                        Text(e, fontSize = 28.sp, modifier = Modifier.clip(CircleShape).clickable {
                            store.launch {
                                store.api.react(them.id, e, live?.playing?.id ?: them.recent.firstOrNull()?.id)
                                store.playback.notes.tryEmit("Sent $e to ${them.name}")
                            }
                        }.padding(6.dp))
                    }
                }
            }
        }
        them.jamCode?.takeIf { !you }?.let { code ->
            item {
                FilledTonalButton(onClick = { store.launch { store.jams.join(code); go.queue() } },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp)) {
                    Icon(Icons.Rounded.Groups, null); Spacer(Modifier.width(8.dp))
                    Text("Join ${them.name}'s jam" + if (them.jamPeople > 0) " · ${them.jamPeople} in it" else "")
                }
            }
        }
        item {
            Segments(listOf("Lately", "Playlists", "Library"), tab, { tab = it },
                Modifier.padding(horizontal = 18.dp, vertical = 10.dp))
        }
        when (tab) {
            0 -> {
                if (them.recent.isEmpty()) item { Empty("Nothing played lately.") }
                else item {
                    Row(Modifier.padding(horizontal = 18.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilledTonalButton(onClick = { store.play(them.recent, 0, "${them.name} lately") }) {
                            Icon(Icons.Rounded.PlayArrow, null); Spacer(Modifier.width(6.dp)); Text("Play")
                        }
                        FilledTonalButton(onClick = { store.play(them.recent.shuffled(), 0, "${them.name} lately") }) {
                            Icon(Icons.Rounded.Shuffle, null); Spacer(Modifier.width(6.dp)); Text("Shuffle")
                        }
                    }
                }
                items(them.recent, key = { "r${it.id}" }) { t ->
                    SongRow(t, onClick = { store.play(them.recent, them.recent.indexOf(t), "${them.name} lately") },
                        lit = t.id == now.track?.id, modifier = Modifier.padding(horizontal = 8.dp))
                }
            }
            1 -> {
                if (lists.isEmpty()) item { Empty("No playlists to see.") }
                items(lists, key = { "p${it.id}" }) { pl -> PlaylistRow(pl) }
            }
            else -> item { TheirLibrary(them) }
        }
    }
}

@Composable
private fun Stat(n: String, label: String) {
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(n, style = MaterialTheme.typography.titleLarge)
        Text(label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private fun monthYear(yyyyMm: String): String = runCatching {
    val m = yyyyMm.substring(5, 7).toInt()
    java.time.Month.of(m).getDisplayName(java.time.format.TextStyle.SHORT, java.util.Locale.getDefault()) + " " + yyyyMm.take(4)
}.getOrDefault(yyyyMm)

/** What they have on (or had last): the cover, the song, where from, and a way to hear it too. */
@Composable
private fun PlayingNowCard(p: Person) {
    val store = LocalStore.current
    val t: Track = p.playing ?: return
    Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 12.dp).tonal(corner = 22.dp).padding(12.dp),
        verticalAlignment = Alignment.CenterVertically) {
        TrackArt(t, 64.dp, corner = 12.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(if (p.playingNow) "PLAYING NOW" else "LAST PLAYED" + (agoWords(p.playingAt)?.let { " · ${it.uppercase()}" } ?: ""),
                style = dance.duckduck.wetowl.ui.theme.Kicker,
                color = if (p.playingNow) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
            Text(t.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(listOfNotNull(t.artistLine, p.queue?.let { "from $it" }).joinToString(" · "), style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        IconButton(onClick = { store.play(listOf(t), 0, "With ${p.name}") }) {
            Icon(Icons.Rounded.PlayArrow, "Play it here too", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

/** Their library, sixty at a time. */
@Composable
private fun TheirLibrary(them: PersonPage) {
    val store = LocalStore.current
    var items by remember(them.id) { mutableStateOf<List<Track>?>(null) }
    var total by remember(them.id) { mutableIntStateOf(0) }
    var loading by remember { mutableStateOf(false) }
    LaunchedEffect(them.id) {
        runCatching { store.api.theirLibrary(them.id, 0) }.onSuccess { items = it.items; total = it.total }
    }
    val l = items
    Column {
        when {
            l == null -> Loading()
            l.isEmpty() -> Empty("Nothing in their library yet.")
            else -> {
                Text("${"%,d".format(total)} songs", style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp))
                l.forEachIndexed { i, t ->
                    SongRow(t, onClick = { store.play(l, i, "${them.name}'s library") }, modifier = Modifier.padding(horizontal = 8.dp))
                }
                if (l.size < total) TextButton(enabled = !loading, onClick = {
                    loading = true
                    store.launch {
                        try { items = l + store.api.theirLibrary(them.id, l.size).items } finally { loading = false }
                    }
                }, modifier = Modifier.fillMaxWidth()) { Text(if (loading) "Loading…" else "Show more of ${total - l.size}") }
            }
        }
    }
}
