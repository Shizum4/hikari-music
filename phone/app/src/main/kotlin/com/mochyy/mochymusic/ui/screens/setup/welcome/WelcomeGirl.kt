// the welcome girl on screen: one picture of her, moved a little each frame by the idle loop

package com.mochyy.mochymusic.ui.screens.setup.welcome

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Image
import androidx.compose.runtime.Composable
import androidx.compose.runtime.FloatState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import com.mochyy.mochymusic.R

// the welcome picture: one flat drawing, kept alive by the idle loop's breathing and a slight sway of the whole figure
internal object WelcomeArt {
    // the picture's own size, so layouts can keep its shape
    const val FrameWidth = 620f
    const val FrameHeight = 1059f

    // how far across the picture her fingertips reach, so layouts can keep the phone on screen
    const val FingertipsAcross = 0.97f
}

// the girl, sized by the caller to the picture's shape
@Composable
internal fun WelcomeGirl(
    motion: GirlMotion,
    seconds: FloatState,
    modifier: Modifier = Modifier,
) {
    val appear = remember { Animatable(0f) }
    LaunchedEffect(Unit) { appear.animateTo(1f, spring(dampingRatio = 0.9f, stiffness = 90f)) }
    val lift = with(LocalDensity.current) { 40.dp.toPx() }
    Image(
        painter = painterResource(R.drawable.onboarding_girl_welcome),
        contentDescription = null,
        contentScale = ContentScale.FillBounds,
        modifier = modifier.graphicsLayer {
            seconds.floatValue
            val shown = appear.value
            alpha = shown.coerceIn(0f, 1f)
            translationY = (1f - shown) * lift
            // breathing lifts her shoulders a touch from the bottom of the picture, with a slight turn of the whole figure
            val pose = motion.pose
            scaleX = 1f + 0.0012f * pose.breath
            scaleY = 1f + 0.0045f * pose.breath
            rotationZ = pose.headDeg * 0.5f
            transformOrigin = TransformOrigin(0.5f, 1f)
        },
    )
}
