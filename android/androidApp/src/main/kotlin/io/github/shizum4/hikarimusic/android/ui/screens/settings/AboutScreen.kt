package io.github.shizum4.hikarimusic.android.ui.screens.settings

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.dp
import io.github.shizum4.hikarimusic.android.BuildConfig
import io.github.shizum4.hikarimusic.android.LocalMiniPlayerBottomInset
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.app_name
import io.github.shizum4.hikarimusic.shared.generated.resources.logo
import io.github.shizum4.hikarimusic.shared.ui.screens.AboutScreen
import io.github.shizum4.hikarimusic.shared.ui.settings.LocalSettingsPageHasTopBar
import org.jetbrains.compose.resources.painterResource
import org.jetbrains.compose.resources.stringResource

@Composable
fun AndroidAboutScreen(
    onNavigateBack: () -> Unit,
    onDevtoolsUnlocked: () -> Unit = {},
) {
    AboutScreen(
        logo = painterResource(Res.drawable.logo),
        appName = stringResource(Res.string.app_name),
        version = BuildConfig.VERSION_NAME,
        isDebug = BuildConfig.DEBUG,
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 24.dp),
        bottomInset = LocalMiniPlayerBottomInset.current,
        onNavigateBack = onNavigateBack.takeUnless { LocalSettingsPageHasTopBar.current },
        onDevtoolsUnlocked = onDevtoolsUnlocked,
    )
}
