package dance.duckduck.wetowl.ui

import android.net.Uri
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.foundation.background
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Storefront
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.Found
import dance.duckduck.wetowl.core.FoundAlbum
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.addFound
import dance.duckduck.wetowl.core.foundAlbum
import dance.duckduck.wetowl.core.searchEverything
import dance.duckduck.wetowl.core.takeFound
import dance.duckduck.wetowl.core.int
import dance.duckduck.wetowl.ui.theme.RoundButton
import dance.duckduck.wetowl.ui.theme.well
import kotlinx.coroutines.delay

private val PLACES = listOf(
    "all" to "Everywhere", "library" to "Library", "ytmusic" to "YouTube Music", "youtube" to "YouTube",
    "spotify" to "Spotify", "soundcloud" to "SoundCloud", "bandcamp" to "Bandcamp",
)
private val KINDS = listOf(
    "all" to "All", "song" to "Songs", "video" to "Videos", "album" to "Records", "artist" to "Artists",
    "label" to "Labels", "playlist" to "Playlists",
)
val PLACE_NAMES = PLACES.toMap() + mapOf("library" to "your library")

/**
 * One field, one ranked list from everywhere: the library, YouTube Music, Spotify,
 * SoundCloud, Bandcamp. Narrowed by where and by what; words too, when asked.
 */
@Composable
fun SearchScreen(bottom: PaddingValues, initial: String = "") {
    val store = LocalStore.current
    val go = LocalGo.current
    var q by rememberSaveable { mutableStateOf(initial) }
    var where by rememberSaveable { mutableStateOf("all") }
    var kind by rememberSaveable { mutableStateOf("all") }
    var words by rememberSaveable { mutableStateOf(false) }
    var results by remember { mutableStateOf<List<Found>?>(null) }
    var notes by remember { mutableStateOf<Map<String, String>>(emptyMap()) }
    var looking by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var recent by remember { mutableStateOf(store.prefs.recentSearches) }
    val focus = LocalFocusManager.current
    val field = remember { FocusRequester() }

    fun remember(text: String) {
        val t = text.trim(); if (t.length < 2) return
        recent = (listOf(t) + recent.filter { !it.equals(t, true) }).take(12)
        store.prefs.recentSearches = recent
    }

    LaunchedEffect(q, where, kind, words, attempt) {
        val asked = q.trim()
        if (asked.length < 2) { results = null; error = null; return@LaunchedEffect }
        delay(350)
        looking = true
        try {
            val (items, n) = store.api.searchEverything(asked, where, if (words) "song" else kind, words)
            results = items; notes = n; error = null
        } catch (e: ApiError) { error = e.message } finally { looking = false }
    }

    LazyColumn(contentPadding = bottom) {
        item {
            Row(
                Modifier.statusBarsPadding().padding(horizontal = 18.dp, vertical = 14.dp).fillMaxWidth().height(56.dp)
                    .well(corner = 28.dp).padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Rounded.Search, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(10.dp))
                Box(Modifier.weight(1f)) {
                    if (q.isEmpty()) Text(if (words) "Words from a song" else "Songs, records, artists, anywhere",
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    BasicTextField(q, { q = it }, singleLine = true,
                        textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
                        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { remember(q); focus.clearFocus() }),
                        modifier = Modifier.fillMaxWidth().focusRequester(field))
                }
                if (looking) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                else if (q.isNotEmpty()) IconButton(onClick = { q = "" }) { Icon(Icons.Rounded.Close, "Clear") }
            }
        }
        // One row of chips: where to look (a dropdown, since it is set once and left), then
        // what kind of thing — or the words of a song instead.
        item {
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                item(key = "where") {
                    var open by remember { mutableStateOf(false) }
                    Box {
                        FilterChip(selected = where != "all", onClick = { open = true },
                            label = { Text(PLACES.firstOrNull { it.first == where }?.second ?: "Everywhere") },
                            trailingIcon = { Icon(Icons.Rounded.ArrowDropDown, null, Modifier.size(18.dp)) })
                        androidx.compose.material3.DropdownMenu(open, onDismissRequest = { open = false }) {
                            PLACES.forEach { (k, label) ->
                                androidx.compose.material3.DropdownMenuItem(text = { Text(label) },
                                    trailingIcon = { if (k == where) Icon(Icons.Rounded.Check, null) },
                                    onClick = { where = k; open = false })
                            }
                        }
                    }
                }
                item(key = "words") {
                    FilterChip(selected = words, onClick = { words = !words }, label = { Text("Words") },
                        leadingIcon = { Icon(Icons.Rounded.Lyrics, null, Modifier.size(16.dp)) })
                }
                if (!words) items(KINDS.filter { it.first != "all" }, key = { "k" + it.first }) { (k, label) ->
                    FilterChip(selected = kind == k, onClick = { kind = if (kind == k) "all" else k }, label = { Text(label) })
                }
            }
        }
        error?.let { item { ErrorRetry(it, onRetry = { attempt++ }) } }
        val r = results
        if (r != null) {
            if (r.isEmpty() && !looking) item { Empty("Nothing for “$q”.") }
            items(r, key = { "${it.kind}:${it.place}:${it.id}" }) { f -> FoundRow(f) { remember(q) } }
            notes.forEach { (place, note) ->
                item(key = "note$place") {
                    Text("${PLACE_NAMES[place] ?: place}: $note", style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 20.dp, vertical = 6.dp))
                }
            }
        } else if (q.isBlank()) {
            if (recent.isNotEmpty()) {
                item { SectionLabel("Lately") { androidx.compose.material3.TextButton(onClick = {
                    recent = emptyList(); store.prefs.recentSearches = emptyList()
                }) { Text("Clear") } } }
                items(recent, key = { "r$it" }) { text ->
                    Row(Modifier.fillMaxWidth().clickable { q = text }.padding(horizontal = 20.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.History, null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(20.dp))
                        Spacer(Modifier.width(14.dp))
                        Text(text, style = MaterialTheme.typography.bodyLarge)
                    }
                }
            } else item { Empty("Search the library and everywhere else at once. Something from out there is fetched as it plays.") }
        }
    }
}

/** Play a found song now: from the library at once, from elsewhere fetched as it comes. */
private fun playFound(store: dance.duckduck.wetowl.Store, f: Found) {
    store.launch {
        val t = f.track ?: store.api.addFound(f)
        store.play(listOf(t), 0, "Search")
        if (!t.isReady) store.playback.notes.tryEmit("Fetching “${f.title}” — it plays as soon as it is here")
    }
}

@Composable
private fun FoundRow(f: Found, onTaken: (Track) -> Unit = {}, onUsed: () -> Unit) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    var menuFor by remember { mutableStateOf<Track?>(null) }
    // A song not taken in yet is taken in first, then treated like any other.
    fun taken(then: (Track) -> Unit) = store.launch {
        val t = f.track ?: store.api.addFound(f).also(onTaken)
        then(t)
    }
    if (f.track != null && f.plays) {
        SongRow(f.track, onClick = { onUsed(); store.play(listOf(f.track), 0, "Search") }, lit = f.track.id == now.track?.id,
            subtitle = f.lyric?.let { "“$it”" }, modifier = Modifier.padding(horizontal = 8.dp))
        return
    }
    val round = f.kind == "artist" || f.kind == "label"
    val body: @Composable () -> Unit = { Row(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).clickable {
        onUsed()
        when (f.kind) {
            "artist" -> go.artist(f.title)
            "label" -> go.open("bandcamp?url=${Uri.encode(f.id)}&name=${Uri.encode(f.title)}")
            // One of yours opens as itself; somebody else's opens to be looked at, with a
            // copy of it a tap away.
            "playlist" -> if (f.place == "library") f.id.toIntOrNull()?.let(go::playlist)
                else go.open("found-album?place=${f.place}&id=${Uri.encode(f.id)}&kind=playlist")
            "folder" -> f.id.toIntOrNull()?.let { go.open("folder/$it") }
            "album" -> if (f.place == "library") go.album(f.title, f.subtitle)
                else go.open("found-album?place=${f.place}&id=${Uri.encode(f.id)}&kind=album")
            else -> playFound(store, f)
        }
    }.padding(horizontal = 18.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
        if (f.coverUrl != null) Artwork(store.api.absolute(f.coverUrl), 48.dp, corner = if (round) 24.dp else 10.dp)
        else Box(Modifier.size(48.dp).clip(CircleShape).well(circle = true), contentAlignment = Alignment.Center) {
            Icon(when (f.kind) {
                "artist" -> Icons.Rounded.Person; "album" -> Icons.Rounded.Album; "label" -> Icons.Rounded.Storefront
                "playlist" -> Icons.AutoMirrored.Rounded.QueueMusic; "folder" -> Icons.Rounded.Folder
                else -> Icons.Rounded.LibraryMusic
            }, null, tint = MaterialTheme.colorScheme.primary)
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(f.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
            val kindWord = when (f.kind) { "album" -> "Record"; "artist" -> "Artist"; "label" -> "Label"
                "playlist" -> "Playlist"; "folder" -> "Folder"; "video" -> "Video"; else -> null }
            Text(f.lyric?.let { "“$it”" } ?: listOfNotNull(kindWord, f.subtitle.ifBlank { null }, f.year,
                PLACE_NAMES[f.place]?.takeIf { f.place != "library" }).joinToString(" · "),
                maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (f.plays) {
            Text(formatTime(f.durationMs), style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
            IconButton(onClick = {
                onUsed()
                taken { t ->
                    store.playback.playNext(t)
                    store.playback.notes.tryEmit("Playing ${f.title} next")
                }
            }) { Icon(Icons.Rounded.Add, "Play next", tint = MaterialTheme.colorScheme.primary) }
            IconButton(onClick = { taken { menuFor = it } }) {
                Icon(Icons.Rounded.MoreVert, "More", tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    } }
    if (f.plays) SwipeRow(onNext = { onUsed(); taken { swipeAdd(store, listOf(it), f.title) } },
        afterLast = swipeAfterLast()) { body() } else body()
    menuFor?.let { SongSheet(it, onDismiss = { menuFor = null }) }
}

/**
 * Songs on a list arriving in the house — fetched, failed, renamed — as they happen, so the
 * list can show it the way a record's page does instead of standing still until it is
 * opened again. [watching] says which songs the list holds; [any] hears every song's news
 * (a copy still filling up holds songs it does not know the ids of yet).
 */
@Composable
internal fun HouseNews(key: Any?, watching: () -> Set<Int>, any: Boolean = false, onNews: (Int) -> Unit) {
    val store = LocalStore.current
    LaunchedEffect(key) {
        store.others.collect { e ->
            if (e.name != "track_ready" && e.name != "track_failed" && e.name != "track_updated") return@collect
            val tid = e.data.int("track_id") ?: e.data.int("id") ?: return@collect
            if (any || tid in watching()) runCatching { onNews(tid) }
        }
    }
}

/** How much of a found list the house has: "12 of 30 here · 3 fetching". */
private fun houseLine(rows: List<Found>): String? {
    val songs = rows.filter { it.plays }
    val here = songs.mapNotNull { it.track }
    if (here.isEmpty()) return null
    val ready = here.count { it.isReady }
    val coming = here.count { !it.isReady && !it.isFailed }
    return listOfNotNull(if (ready == songs.size) "all here" else "$ready of ${songs.size} here",
        coming.takeIf { it > 0 }?.let { "$it fetching" }).joinToString(" · ")
}

/** Where a whole list can be kept as a copy that follows the original. */
private val KEEPABLE = setOf("ytmusic", "soundcloud", "bandcamp")

/** A record or a playlist found somewhere else, opened: what is on it, to play, take in, or keep a copy of. */
@Composable
fun FoundAlbumScreen(place: String, id: String, bottom: PaddingValues, kind: String = "album") {
    val store = LocalStore.current
    var a by remember { mutableStateOf<FoundAlbum?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var taking by remember { mutableStateOf(false) }
    LaunchedEffect(place, id, attempt) {
        try { a = store.api.foundAlbum(place, id, kind); error = null } catch (e: ApiError) { error = e.message }
    }
    // A song here that the house fetches, or fails to, changes its row there and then.
    HouseNews(place to id, watching = { a?.tracks?.mapNotNull { it.track?.id }?.toSet() ?: emptySet() }) { tid ->
        store.launch {
            val fresh = runCatching { store.api.track(tid) }.getOrNull() ?: return@launch
            a = a?.let { cur -> cur.copy(tracks = cur.tracks.map { if (it.track?.id == tid) it.copy(track = fresh, known = true) else it }) }
        }
    }
    val al = a
    Box(Modifier.fillMaxSize()) {
        if (al == null) Box(Modifier.statusBarsPadding().padding(top = 56.dp)) {
            if (error != null) ErrorRetry(error!!, { attempt++ }) else Loading()
        } else {
            fun took(f: Found, t: Track) {
                a = a?.let { cur -> cur.copy(tracks = cur.tracks.map { if (it.place == f.place && it.id == f.id) it.copy(track = t, known = true) else it }) }
            }
            // Each song as it is taken in shows as the library's own row, there and then:
            // playable, swipeable, with its menu, without opening the record again.
            suspend fun takeAll(): List<Track> = al.tracks.filter { it.plays }.map { f ->
                f.track ?: store.api.addFound(f).also { took(f, it) }
            }
            LazyColumn(contentPadding = bottom) {
                item {
                    CollectionHead(store.api.absolute(al.coverUrl), al.title,
                        listOfNotNull(al.artist, al.year, "${al.tracks.size} songs", houseLine(al.tracks),
                            PLACE_NAMES[place]).joinToString(" · "),
                        kicker = if (kind == "playlist") "Playlist" else "Record",
                        onPlay = { taking = true; store.launch { try { store.play(takeAll(), 0, al.title) } finally { taking = false } } },
                        onShuffle = { taking = true; store.launch { try { store.play(takeAll().shuffled(), 0, al.title) } finally { taking = false } } },
                        playEnabled = !taking && al.tracks.isNotEmpty(),
                        extra = {
                            RoundButton(Icons.Rounded.Add, "Add the whole record to the library", {
                                taking = true
                                store.launch {
                                    try {
                                        val got = takeAll()
                                        store.playback.notes.tryEmit("Taking in ${got.size} songs from ${al.title}")
                                    } finally { taking = false }
                                }
                            }, size = 52.dp, enabled = !taking)
                            // A copy among your playlists that follows the original: "Sync
                            // now" in its menu reads it again from there. Pressed again
                            // here, it refreshes the copy you have rather than making another.
                            if (place in KEEPABLE) RoundButton(Icons.Rounded.LibraryAdd, "Save a copy to your playlists", {
                                taking = true
                                store.launch {
                                    try {
                                        store.api.takeFound(place, id, kind, al.title.ifBlank { null })
                                        store.playback.notes.tryEmit("Saving “${al.title}” to your playlists — it follows the original")
                                    } finally { taking = false }
                                    // The copy is made in the background: its songs reach the
                                    // house over the next while, and each row here turns into the
                                    // house's own (fetching, then ready) as it does.
                                    for (wait in listOf(4L, 10L, 20L, 40L)) {
                                        delay(wait * 1000)
                                        runCatching { a = store.api.foundAlbum(place, id, kind) }
                                    }
                                    store.refreshPlaylists()
                                }
                            }, size = 52.dp, enabled = !taking)
                        })
                }
                items(al.tracks, key = { "t" + it.id }) { f -> FoundRow(f, onTaken = { took(f, it) }) {} }
            }
        }
        FloatingTop()
    }
}
