// SoundCloudCollectionScreen.kt

package com.mochyy.mochymusic.ui.screens.search

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import androidx.hilt.navigation.compose.hiltViewModel
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.navigation.NavController
import coil3.compose.AsyncImage
import com.mochyy.mochymusic.LocalPlayerAwareWindowInsets
import com.mochyy.mochymusic.LocalPlayerConnection
import com.mochyy.mochymusic.R
import com.mochyy.mochymusic.extensions.toMediaItem
import com.mochyy.mochymusic.importer.MusicImportService
import com.mochyy.mochymusic.importer.SoundCloudLink
import com.mochyy.mochymusic.playback.queues.ListQueue
import com.mochyy.mochymusic.ui.theme.CircleShape
import com.mochyy.mochymusic.ui.theme.RoundedCornerShape
import dagger.hilt.android.lifecycle.HiltViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import javax.inject.Inject

/** what the page shows while it loads, once it has loaded, and when soundcloud wouldn't answer */
internal sealed interface SoundCloudPage {
    data object Loading : SoundCloudPage
    data class Ready(val collection: SoundCloudLink.Collection) : SoundCloudPage
    data object Failed : SoundCloudPage
}

@HiltViewModel
internal class SoundCloudCollectionViewModel @Inject constructor(
    savedState: SavedStateHandle,
    private val importService: MusicImportService,
) : ViewModel() {
    private val kind: String = savedState["kind"] ?: SoundCloudLink.ALBUM
    private val id: String = savedState["id"] ?: ""

    private val _page = MutableStateFlow<SoundCloudPage>(SoundCloudPage.Loading)
    val page: StateFlow<SoundCloudPage> = _page.asStateFlow()

    private val _saved = MutableStateFlow(false)
    val saved: StateFlow<Boolean> = _saved.asStateFlow()

    init {
        load()
    }

    fun load() {
        _page.value = SoundCloudPage.Loading
        viewModelScope.launch {
            _page.value = runCatching { SoundCloudLink.collection(kind, id) }
                .fold({ SoundCloudPage.Ready(it) }, { SoundCloudPage.Failed })
        }
    }

    /** puts an album or playlist in the library the same way a pasted soundcloud link does */
    fun save(collection: SoundCloudLink.Collection) {
        val url = collection.shareUrl ?: return
        viewModelScope.launch {
            val parsed = runCatching { SoundCloudLink.fetch(url) }.getOrNull() ?: return@launch
            _saved.value = importService.startImport(parsed)
        }
    }
}

@Composable
internal fun SoundCloudCollectionScreen(navController: NavController, viewModel: SoundCloudCollectionViewModel = hiltViewModel()) {
    val page by viewModel.page.collectAsState()
    val saved by viewModel.saved.collectAsState()
    val playerConnection = LocalPlayerConnection.current
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val bottom = LocalPlayerAwareWindowInsets.current.asPaddingValues().calculateBottomPadding()

    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        when (val shown = page) {
            SoundCloudPage.Loading -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            SoundCloudPage.Failed -> Column(Modifier.align(Alignment.Center).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(stringRes(R.string.error_unknown), color = MaterialTheme.colorScheme.onBackground, fontWeight = FontWeight.Bold)
                Spacer(Modifier.height(12.dp))
                Pill(stringRes(R.string.retry), primary = true, modifier = Modifier.width(160.dp)) { viewModel.load() }
            }
            is SoundCloudPage.Ready -> {
                val collection = shown.collection
                val queueOf = { startIndex: Int, shuffled: Boolean ->
                    val items = collection.tracks.map { it.toMediaItem() }.let { if (shuffled) it.shuffled() else it }
                    playerConnection?.playQueue(ListQueue(title = collection.title, items = items, startIndex = if (shuffled) 0 else startIndex))
                    Unit
                }
                LazyColumn(Modifier.fillMaxSize(), contentPadding = androidx.compose.foundation.layout.PaddingValues(top = top + 64.dp, bottom = bottom + 24.dp)) {
                    item(key = "header") {
                        Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                            AsyncImage(
                                model = collection.cover,
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.size(200.dp).clip(if (collection.saveable) RoundedCornerShape(24.dp) else CircleShape).background(MaterialTheme.colorScheme.surfaceVariant),
                            )
                            Spacer(Modifier.height(18.dp))
                            Text(
                                collection.title,
                                color = MaterialTheme.colorScheme.onBackground,
                                fontSize = 28.sp,
                                lineHeight = 32.sp,
                                fontWeight = FontWeight.Bold,
                                letterSpacing = (-0.04).em,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            collection.subtitle?.let {
                                Spacer(Modifier.height(4.dp))
                                Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                            }
                            Spacer(Modifier.height(20.dp))
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Pill(stringRes(R.string.play), primary = true, modifier = Modifier.weight(1f)) { queueOf(0, false) }
                                Pill(stringRes(R.string.shuffle), primary = false, modifier = Modifier.weight(1f)) { queueOf(0, true) }
                            }
                            if (collection.saveable) {
                                Spacer(Modifier.height(10.dp))
                                Pill(
                                    stringRes(if (saved) R.string.soundcloud_saved else R.string.soundcloud_save),
                                    primary = false,
                                    modifier = Modifier.fillMaxWidth(),
                                ) { if (!saved) viewModel.save(collection) }
                            }
                            Spacer(Modifier.height(18.dp))
                        }
                    }
                    itemsIndexed(collection.tracks, key = { _, song -> song.id }) { index, song ->
                        Row(
                            Modifier.fillMaxWidth().clickable { queueOf(index, false) }.padding(horizontal = 24.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            AsyncImage(
                                model = song.thumbnail,
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.size(48.dp).clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.surfaceVariant),
                            )
                            Spacer(Modifier.width(14.dp))
                            Column(Modifier.weight(1f)) {
                                Text(song.title, color = MaterialTheme.colorScheme.onBackground, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    song.artists.joinToString { it.name },
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }
        Box(
            Modifier.padding(start = 12.dp, top = top + 8.dp).size(44.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).clickable { navController.navigateUp() },
            contentAlignment = Alignment.Center,
        ) {
            Icon(painterResource(R.drawable.arrow_back), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun stringRes(id: Int): String = androidx.compose.ui.res.stringResource(id)

// the app's pill: full round, 50 high, dips to 0.97 when pressed
@Composable
private fun Pill(text: String, primary: Boolean, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val interaction = androidx.compose.runtime.remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = modifier
            .graphicsLayer {
                val dip = if (pressed) 0.97f else 1f
                scaleX = dip
                scaleY = dip
            }
            .height(50.dp)
            .clip(CircleShape)
            .background(if (primary) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceVariant)
            .clickable(interactionSource = interaction, indication = null, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text,
            color = if (primary) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 15.sp,
            fontWeight = FontWeight.Bold,
        )
    }
}
