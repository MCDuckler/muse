package com.ryanheise.just_audio;

import android.content.Context;
import androidx.media3.database.StandaloneDatabaseProvider;
import androidx.media3.datasource.DataSource;
import androidx.media3.datasource.cache.CacheDataSource;
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor;
import androidx.media3.datasource.cache.SimpleCache;
import java.io.File;
import java.util.Map;

/**
 * WetOwl: the songs this phone streamed, kept so that playing one again costs no data.
 *
 * <p>A source opts in by carrying the header {@link #KEY_HEADER}: its value names the
 * song's bytes (track, file and quality), which the stream URL cannot — the signed key in
 * it changes every session. The header is taken off before the request goes out. What is
 * kept is exactly what the player read: a song skipped after ten seconds is ten seconds'
 * worth, not a whole download behind the listener's back. The oldest go first once the
 * cache is over {@link #MAX_BYTES_HEADER} (a gigabyte unless the first source says
 * otherwise). One cache for the process, as ExoPlayer requires of a folder.
 */
final class WetowlSongCache {
    static final String KEY_HEADER = "X-Wetowl-Cache-Key";
    static final String MAX_BYTES_HEADER = "X-Wetowl-Cache-Max";
    private static final long DEFAULT_MAX_BYTES = 1024L * 1024 * 1024;

    private static SimpleCache cache;

    private WetowlSongCache() {}

    private static synchronized SimpleCache get(Context context, long maxBytes) {
        if (cache == null) {
            File dir = new File(context.getCacheDir(), "wetowl-songs");
            cache = new SimpleCache(dir, new LeastRecentlyUsedCacheEvictor(maxBytes),
                    new StandaloneDatabaseProvider(context.getApplicationContext()));
        }
        return cache;
    }

    /** [upstream], reading through the cache where [headers] asks for it. Takes the
     *  cache's own headers out of [headers] either way. */
    static DataSource.Factory wrap(Context context, DataSource.Factory upstream,
                                   Map<String, String> headers) {
        if (headers == null) return upstream;
        final String key = headers.remove(KEY_HEADER);
        final String max = headers.remove(MAX_BYTES_HEADER);
        if (key == null || key.isEmpty()) return upstream;
        long maxBytes = DEFAULT_MAX_BYTES;
        if (max != null) {
            try {
                maxBytes = Math.max(64L * 1024 * 1024, Long.parseLong(max));
            } catch (NumberFormatException ignored) {
            }
        }
        final SimpleCache songs;
        try {
            songs = get(context, maxBytes);
        } catch (RuntimeException e) {
            // A folder that cannot be opened (the disk full, another process holding it):
            // the song streams as it always did.
            return upstream;
        }
        return new CacheDataSource.Factory()
                .setCache(songs)
                .setUpstreamDataSourceFactory(upstream)
                .setCacheKeyFactory(dataSpec -> key)
                .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR);
    }
}
