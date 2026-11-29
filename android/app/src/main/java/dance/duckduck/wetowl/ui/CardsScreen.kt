package dance.duckduck.wetowl.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.Card
import dance.duckduck.wetowl.core.CardDetails
import dance.duckduck.wetowl.core.cardDetails
import dance.duckduck.wetowl.core.cards
import dance.duckduck.wetowl.core.followGenre
import dance.duckduck.wetowl.core.unfollowGenre
import dance.duckduck.wetowl.ui.theme.tonal

private val SERVICES = listOf(null to "Everything", "bandcamp" to "Bandcamp", "soundcloud" to "SoundCloud", "youtube" to "YouTube")

/**
 * The feed: song after song, as big as the screen allows, in one long list. Each card is
 * the record's art, the song and who it is by, a row of what anybody does with a song
 * they like — a playlist, next, the queue, a heart, not for me — then the genres it is
 * filed under, each to follow, and what people said about it.
 */
@Composable
fun CardsScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    var service by remember { mutableStateOf<String?>(null) }
    var cards by remember(service) { mutableStateOf<List<Card>>(emptyList()) }
    var total by remember(service) { mutableIntStateOf(-1) }
    var loading by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    // More cards once the last few are in sight.
    val nearEnd by remember {
        derivedStateOf { (list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= list.layoutInfo.totalItemsCount - 4 }
    }
    LaunchedEffect(service, nearEnd, cards.size) {
        if (loading || !nearEnd || (total >= 0 && cards.size >= total)) return@LaunchedEffect
        loading = true
        runCatching {
            val (more, t) = store.api.cards(cards.size, service)
            cards = cards + more.filter { m -> cards.none { it.track.id == m.track.id } }
            total = if (more.isEmpty()) cards.size else t
        }
        loading = false
    }
    LazyColumn(state = list, contentPadding = bottom, modifier = Modifier.fillMaxSize()) {
        item(key = "top") {
            Row(Modifier.statusBarsPadding().padding(start = 4.dp, end = 16.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = go::back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
                Text("The feed", style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f))
            }
        }
        item(key = "services") {
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(SERVICES.size) { j ->
                    val (k, label) = SERVICES[j]
                    FilterChip(selected = service == k, onClick = { service = k }, label = { Text(label) })
                }
            }
        }
        if (cards.isEmpty()) item(key = "empty") {
            Box(Modifier.fillMaxWidth().padding(top = 80.dp)) {
                if (total == 0) Empty("Nothing in the feed yet. Follow some acts and genres, and play some music.") else Loading()
            }
        }
        itemsIndexed(cards, key = { i, c -> "$i-${c.track.id}" }) { i, c ->
            FeedCard(c, i, if (total > 0) total else cards.size,
                onPlay = { store.play(cards.map { it.track }, i, "Discover feed") },
                onDislike = {
                    store.launch { store.api.dislike(c.track.id) }
                    cards = cards.filter { it.track.id != c.track.id }
                    store.playback.notes.tryEmit("Not for you: fewer like it")
                })
        }
        if (loading && cards.isNotEmpty()) item(key = "more") { Loading() }
    }
}

@Composable
private fun FeedCard(c: Card, index: Int, count: Int, onPlay: () -> Unit, onDislike: () -> Unit) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    val favs by store.favourites.collectAsState()
    var details by remember(c.track.id) { mutableStateOf<CardDetails?>(null) }
    var following by remember(c.track.id) { mutableStateOf<Set<String>>(emptySet()) }
    var adding by remember { mutableStateOf(false) }
    LaunchedEffect(c.track.id) { runCatching { details = store.api.cardDetails(c.track.id) } }
    val t = c.track
    val scheme = MaterialTheme.colorScheme
    val playingThis = now.track?.id == t.id && now.playing
    fun play() { if (now.track?.id == t.id) store.playback.toggle() else onPlay() }

    Column(Modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 16.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(c.why.ifBlank { c.listName }.uppercase(), style = dance.duckduck.wetowl.ui.theme.Kicker,
                color = scheme.primary, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("${index + 1} / $count", style = MaterialTheme.typography.labelSmall, color = scheme.onSurfaceVariant)
        }
        Spacer(Modifier.height(10.dp))
        // The art: a tap plays from here on down the feed.
        BoxWithConstraints(Modifier.fillMaxWidth(), contentAlignment = Alignment.BottomStart) {
            val side = maxWidth
            Box(Modifier.clip(RoundedCornerShape(20.dp)).clickable { play() }) {
                TrackArt(t, side, corner = 20.dp, small = false)
            }
            Box(Modifier.padding(12.dp).size(56.dp).clip(CircleShape).background(scheme.primary).clickable { play() },
                contentAlignment = Alignment.Center) {
                Icon(if (playingThis) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (playingThis) "Pause" else "Play",
                    tint = scheme.onPrimary, modifier = Modifier.size(32.dp))
            }
        }
        Spacer(Modifier.height(12.dp))
        Text(t.name, style = MaterialTheme.typography.headlineSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(listOfNotNull(t.artistLine, t.album?.takeIf { it.isNotBlank() }).joinToString(" · "),
            style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis,
            modifier = Modifier.clickable(enabled = t.artists.isNotEmpty()) { t.artists.firstOrNull()?.let { go.artist(it) } })
        Spacer(Modifier.height(10.dp))
        // What anybody does with a song they like.
        Row(Modifier.fillMaxWidth().tonal(corner = 18.dp).padding(vertical = 2.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
            CardAction(Icons.AutoMirrored.Rounded.PlaylistAdd, "Add to a playlist") { adding = true }
            CardAction(Icons.Rounded.SkipNext, "Play next") {
                store.playback.playNext(t); store.playback.notes.tryEmit("Playing next: ${t.name}")
            }
            CardAction(Icons.AutoMirrored.Rounded.QueueMusic, "Add to queue") {
                store.playback.addToEnd(t); store.playback.notes.tryEmit("Added to the queue: ${t.name}")
            }
            val fav = t.id in favs
            CardAction(if (fav) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                if (fav) "Remove from favourites" else "Add to favourites", lit = fav) { store.launch { store.setFavourite(t, !fav) } }
            CardAction(Icons.Rounded.ThumbDown, "Not for me", onClick = onDislike)
        }
        details?.let { d ->
            if (d.genres.isNotEmpty()) {
                Text("FILED UNDER", style = dance.duckduck.wetowl.ui.theme.Kicker, color = scheme.onSurfaceVariant,
                    modifier = Modifier.padding(top = 16.dp, bottom = 6.dp))
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    d.genres.forEach { g ->
                        val on = g in following
                        FilterChip(selected = on, onClick = {
                            following = if (on) following - g else following + g
                            store.launch { if (on) store.api.unfollowGenre(g) else store.api.followGenre(g) }
                        }, label = { Text(g) },
                            leadingIcon = { Icon(if (on) Icons.Rounded.Check else Icons.Rounded.Add, null, Modifier.size(16.dp)) })
                    }
                }
            }
            if (d.comments.isNotEmpty()) {
                Text(if (d.source == "soundcloud") "SAID ON SOUNDCLOUD" else "SUPPORTED BY", style = dance.duckduck.wetowl.ui.theme.Kicker,
                    color = scheme.onSurfaceVariant, modifier = Modifier.padding(top = 16.dp, bottom = 4.dp))
                d.comments.take(3).forEach { cm ->
                    Row(Modifier.padding(vertical = 5.dp)) {
                        Avatar(cm.name, cm.avatar, 30.dp)
                        Spacer(Modifier.width(10.dp))
                        Column {
                            Text(cm.name, style = MaterialTheme.typography.labelLarge)
                            Text(cm.text, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant,
                                maxLines = 4, overflow = TextOverflow.Ellipsis)
                        }
                    }
                }
            }
            if (d.genres.isEmpty() && d.comments.isEmpty()) d.about?.takeIf { it.isNotBlank() }?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant,
                    maxLines = 4, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 12.dp))
            }
        }
    }
    HorizontalDivider(Modifier.padding(horizontal = 18.dp), color = scheme.outlineVariant)
    if (adding) AddToPlaylistDialog(listOf(t), onDone = { adding = false })
}

@Composable
private fun CardAction(icon: ImageVector, label: String, lit: Boolean = false, onClick: () -> Unit) {
    IconButton(onClick = onClick) {
        Icon(icon, label, tint = if (lit) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface)
    }
}
