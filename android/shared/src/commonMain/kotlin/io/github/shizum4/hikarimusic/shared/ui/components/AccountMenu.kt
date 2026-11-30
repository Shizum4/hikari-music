@file:OptIn(ExperimentalMaterial3ExpressiveApi::class)

package io.github.shizum4.hikarimusic.shared.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import io.github.shizum4.hikarimusic.shared.BuildConfig
import io.github.shizum4.hikarimusic.shared.generated.resources.Res
import io.github.shizum4.hikarimusic.shared.generated.resources.account_login_with_token
import io.github.shizum4.hikarimusic.shared.generated.resources.account_login_with_token_hint
import io.github.shizum4.hikarimusic.shared.generated.resources.account_logout_confirm
import io.github.shizum4.hikarimusic.shared.generated.resources.account_menu_license
import io.github.shizum4.hikarimusic.shared.generated.resources.account_menu_title
import io.github.shizum4.hikarimusic.shared.generated.resources.account_sign_in
import io.github.shizum4.hikarimusic.shared.generated.resources.account_user_icon
import io.github.shizum4.hikarimusic.shared.generated.resources.action_logout
import io.github.shizum4.hikarimusic.shared.generated.resources.cancel
import io.github.shizum4.hikarimusic.shared.generated.resources.integrations
import io.github.shizum4.hikarimusic.shared.generated.resources.listen_together
import io.github.shizum4.hikarimusic.shared.generated.resources.menu_history
import io.github.shizum4.hikarimusic.shared.generated.resources.settings
import io.github.shizum4.hikarimusic.shared.generated.resources.statistics
import io.github.shizum4.hikarimusic.shared.generated.resources.switch_youtube_channel
import io.github.shizum4.hikarimusic.shared.ui.components.AlertDialog
import io.github.shizum4.hikarimusic.shared.ui.components.images.AsyncImage
import io.github.shizum4.hikarimusic.shared.ui.icons.MetrolistIcons
import io.github.shizum4.hikarimusic.shared.ui.navigation.navigationPopupSource
import io.github.shizum4.hikarimusic.shared.ui.settings.SettingsNavigationRow
import io.github.shizum4.hikarimusic.shared.ui.utils.segmentedGroupShape
import io.github.shizum4.hikarimusic.shared.ui.utils.toPolygonShape
import io.github.shizum4.hikarimusic.shared.ui.utils.verticalScrollWithDrag
import kotlinx.coroutines.delay
import org.jetbrains.compose.resources.stringResource
import kotlin.time.Duration.Companion.milliseconds
import androidx.compose.ui.window.Popup as PlatformPopup

@Composable
fun AccountMenu(
    onDismiss: () -> Unit,
    onNavigateToStatistics: (() -> Unit)? = null,
    onNavigateToIntegrations: () -> Unit,
    onNavigateToSettings: () -> Unit,
    onNavigateToHistory: (() -> Unit)? = null,
    showStatistics: Boolean = true,
    showIntegrations: Boolean = true,
    alignToAnchorEnd: Boolean = false,
    menuMaxWidth: Dp = 360.dp,
    initialFocusRequester: FocusRequester? = null,
    focusModifier: @Composable (Shape) -> Modifier = { Modifier },
    afterMenuContent: (@Composable ColumnScope.((() -> Unit) -> Unit) -> Unit)? = null,
    beforeMenuContent: (@Composable ColumnScope.((() -> Unit) -> Unit) -> Unit)? = null,
) {
    val dismissal = remember { AccountMenuDismissal() }
    val density = LocalDensity.current
    val windowSize = LocalWindowInfo.current.containerSize
    val popupSpacing = with(density) { 4.dp.roundToPx() }
    val windowWidth = with(density) { windowSize.width.toDp() }
    val windowHeight = with(density) { windowSize.height.toDp() }
    val menuWidth = (windowWidth - 16.dp).coerceAtMost(menuMaxWidth)
    val maxMenuHeight = (windowHeight - 64.dp).coerceIn(240.dp, 640.dp)
    val popupPositionProvider =
        remember(popupSpacing, alignToAnchorEnd) {
            object : PopupPositionProvider {
                override fun calculatePosition(
                    anchorBounds: IntRect,
                    windowSize: IntSize,
                    layoutDirection: LayoutDirection,
                    popupContentSize: IntSize,
                ): IntOffset {
                    val anchorToRight =
                        if (alignToAnchorEnd) {
                            layoutDirection == LayoutDirection.Ltr
                        } else {
                            layoutDirection == LayoutDirection.Rtl
                        }
                    val desiredX =
                        if (anchorToRight) {
                            anchorBounds.right - popupContentSize.width
                        } else {
                            anchorBounds.left
                        }
                    val belowAnchor = anchorBounds.bottom + popupSpacing
                    val aboveAnchor = anchorBounds.top - popupSpacing - popupContentSize.height
                    val desiredY =
                        if (belowAnchor + popupContentSize.height <= windowSize.height) {
                            belowAnchor
                        } else {
                            aboveAnchor
                        }
                    return IntOffset(
                        desiredX.coerceIn(0, (windowSize.width - popupContentSize.width).coerceAtLeast(0)),
                        desiredY.coerceIn(0, (windowSize.height - popupContentSize.height).coerceAtLeast(0)),
                    )
                }
            }
        }

    val animateDismiss = { dismissal.dismiss() }
    val menuContent: @Composable () -> Unit = {
        AccountMenuContainer(
            modifier =
                Modifier
                    .width(menuWidth)
                    .heightIn(max = maxMenuHeight),
            shape = RoundedCornerShape(28.dp),
            color = MaterialTheme.colorScheme.surfaceContainerLow,
        ) {
            AccountMenuContent(
                onDismiss = dismissal::dismiss,
                onNavigateToStatistics = onNavigateToStatistics,
                onNavigateToIntegrations = onNavigateToIntegrations,
                onNavigateToSettings = onNavigateToSettings,
                onNavigateToHistory = onNavigateToHistory,
                showStatistics = showStatistics,
                showIntegrations = showIntegrations,
                modifier = Modifier.padding(14.dp),
                initialFocusRequester = initialFocusRequester,
                focusModifier = focusModifier,
                afterMenuContent = afterMenuContent,
                beforeMenuContent = beforeMenuContent,
            )
        }
    }
    PopupVisibility(dismissal.visible, onHidden = { dismissal.finish(onDismiss) }) {
        val interactive = checkNotNull(LocalPopupSession.current).state.acceptsInput
        val dismissRequest = { if (interactive) animateDismiss() }
        AccountMenuScrim(visible = dismissal.visible, onClick = dismissRequest)
        Popup(
            popupPositionProvider = popupPositionProvider,
            onDismissRequest = dismissRequest,
            properties = PopupProperties(focusable = true),
            content = menuContent,
        )
    }
}

@Composable
internal fun AccountMenuContent(
    onDismiss: (() -> Unit) -> Unit,
    onNavigateToStatistics: (() -> Unit)? = null,
    onNavigateToIntegrations: () -> Unit,
    onNavigateToSettings: () -> Unit,
    onNavigateToHistory: (() -> Unit)? = null,
    showStatistics: Boolean = true,
    showIntegrations: Boolean = true,
    modifier: Modifier = Modifier,
    initialFocusRequester: FocusRequester? = null,
    focusModifier: @Composable (Shape) -> Modifier = { Modifier },
    afterMenuContent: (@Composable ColumnScope.((() -> Unit) -> Unit) -> Unit)? = null,
    beforeMenuContent: (@Composable ColumnScope.((() -> Unit) -> Unit) -> Unit)? = null,
) {
    val colorScheme = MaterialTheme.colorScheme
    val showHistory = onNavigateToHistory != null
    val statisticsVisible = showStatistics && onNavigateToStatistics != null

    Column(
        modifier = Modifier.verticalScrollWithDrag(rememberScrollState()).then(modifier),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        beforeMenuContent?.invoke(this, onDismiss)

        if (showHistory || statisticsVisible) {
            AccountMenuGroup(Modifier.expressiveEntrance(2)) {
                if (showHistory) {
                    SettingsNavigationRow(
                        title = stringResource(Res.string.menu_history),
                        icon = MetrolistIcons.Filled.MusicHistory,
                        iconSize = 28.dp,
                        iconTint = colorScheme.primary,
                        trailingContent = null,
                        first = true,
                        last = !statisticsVisible,
                        onClick = {
                            onDismiss(onNavigateToHistory)
                        },
                        focusModifier = focusModifier,
                    )
                }
                if (statisticsVisible) {
                    SettingsNavigationRow(
                        title = stringResource(Res.string.statistics),
                        icon = MetrolistIcons.Filled.SsidChart,
                        iconSize = 28.dp,
                        iconTint = colorScheme.primary,
                        trailingContent = null,
                        first = !showHistory,
                        last = true,
                        onClick = {
                            onDismiss(onNavigateToStatistics)
                        },
                        focusModifier = focusModifier,
                    )
                }
            }
        }

        AccountMenuGroup(Modifier.expressiveEntrance(3)) {
            if (showIntegrations) {
                SettingsNavigationRow(
                    title = stringResource(Res.string.integrations),
                    icon = MetrolistIcons.Outlined.Api,
                    iconSize = 28.dp,
                    iconTint = colorScheme.primary,
                    trailingContent = null,
                    first = true,
                    last = false,
                    onClick = {
                        onDismiss(onNavigateToIntegrations)
                    },
                    focusModifier = focusModifier,
                )
            }
            SettingsNavigationRow(
                title = stringResource(Res.string.settings),
                icon = MetrolistIcons.Outlined.Settings,
                iconSize = 28.dp,
                iconTint = colorScheme.primary,
                trailingContent = null,
                first = !showIntegrations,
                last = true,
                onClick = {
                    onDismiss(onNavigateToSettings)
                },
                focusModifier = focusModifier,
            )
        }

        afterMenuContent?.invoke(this, onDismiss)

        Column(
            modifier = Modifier.fillMaxWidth().expressiveEntrance(4).padding(top = 4.dp, bottom = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                stringResource(Res.string.account_menu_title, BuildConfig.APP_VERSION),
                style = MaterialTheme.typography.labelLarge,
                color = colorScheme.primary,
                textAlign = TextAlign.Center,
            )
            Text(
                stringResource(Res.string.account_menu_license),
                style = MaterialTheme.typography.bodySmall,
                color = colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun AccountMenuScrim(
    visible: Boolean,
    onClick: () -> Unit,
) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(visible) { shown = visible }
    val alpha by animateFloatAsState(
        if (shown) 0.32f else 0f,
        MaterialTheme.motionScheme.fastEffectsSpec(),
        label = "accountMenuScrim",
    )
    val color = MaterialTheme.colorScheme.scrim
    PlatformPopup(popupPositionProvider = FullWindowPosition, properties = PopupProperties(focusable = false)) {
        Box(
            Modifier
                .fillMaxSize()
                .drawBehind { drawRect(color.copy(alpha = alpha)) }
                .focusProperties { canFocus = false }
                .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, onClick = onClick),
        )
    }
}

private object FullWindowPosition : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ) = IntOffset.Zero
}

@Composable
private fun AccountMenuGroup(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp), content = content)
}
