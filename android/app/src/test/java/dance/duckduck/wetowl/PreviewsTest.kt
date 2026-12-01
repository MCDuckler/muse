package dance.duckduck.wetowl

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.test.core.app.ApplicationProvider
import com.github.takahirom.roborazzi.captureRoboImage
import dance.duckduck.wetowl.core.Accent
import dance.duckduck.wetowl.ui.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every Android Studio preview, drawn here too: a preview that no longer draws fails here first. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h891dp-night-xxhdpi", application = android.app.Application::class)
class PreviewsTest {
    @get:Rule val compose = createComposeRule()

    @Test fun everyPreviewDraws() {
        ApplicationProvider.getApplicationContext<Context>().getSharedPreferences("wetowl", Context.MODE_PRIVATE).edit()
            .putString("server", "http://127.0.0.1:9").commit()
        val previews: List<Pair<String, @Composable () -> Unit>> = listOf(
            "song-rows" to { SongRowsPreview() },
            "song-row-densities" to { SongRowDensitiesPreview() },
            "queue" to { QueueListPreview() },
            "bundle" to { BundlePreview() },
            "queue-pills" to { QueuePillsPreview() },
            "playing-bars" to { PlayingBarsPreview() },
            "tab-bar" to { TabBarPreview() },
            "made-cards" to { MadeCardsPreview() },
            "buttons" to { ButtonsPreview() },
            "accent-sky" to { AccentPreview(Accent.SKY) },
            "cover-hue-200" to { CoverThemePreview(200f) },
        )
        var at by mutableIntStateOf(0)
        compose.setContent { previews[at].second() }
        for ((i, p) in previews.withIndex()) {
            at = i
            compose.waitForIdle()
            compose.onRoot().captureRoboImage("build/screens/50-preview-${p.first}.png")
        }
    }
}
