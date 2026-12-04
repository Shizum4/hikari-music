@file:OptIn(
    ExperimentalMaterial3Api::class,
    ExperimentalMaterial3ExpressiveApi::class,
)
@file:Suppress("FunctionName", "ktlint:standard:no-wildcard-imports")

package io.github.shizum4.hikarimusic.shared.ui.settings

import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_overview
import io.github.shizum4.hikarimusic.shared.generated.resources.spotify_account_title
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.vector.ImageVector
import io.github.shizum4.hikarimusic.shared.generated.resources.*
import io.github.shizum4.hikarimusic.shared.settings.Settings
import io.github.shizum4.hikarimusic.shared.ui.icons.HikariIcons
import org.jetbrains.compose.resources.stringResource

@Composable
fun rememberHikariSettingsRegistry(
    host: SharedSettingsHost,
    @Suppress("UNUSED_PARAMETER") settingsRevision: Int,
): SettingsUiRegistry {
    val builder = SettingsUiRegistryBuilder()
    builder.registerAppearanceSettings(host)
    builder.registerPlaybackSettings(host)
    builder.registerContentSettings(host)
    builder.registerLyricsSettings(host)
    builder.registerPrivacySettings(host)

    @Composable
    fun customPage(
        id: SettingsPageId,
        title: String,
        subtitle: String?,
        icon: ImageVector,
        tone: SettingsTone,
    ) {
        if (id in host.availablePages) {
            val labels =
                when (id) {
                    SettingsPageId.STORAGE -> {
                        buildList {
                            addAll(
                                listOf(
                                    Res.string.downloads,
                                    Res.string.download_location,
                                    Res.string.download_progress_notifications,
                                    Res.string.download_completion_notifications,
                                    Res.string.clear_all_downloads,
                                    Res.string.song_cache,
                                    Res.string.max_song_cache_size,
                                    Res.string.clear_song_cache,
                                    Res.string.image_cache,
                                    Res.string.max_image_cache_size,
                                    Res.string.clear_image_cache,
                                ),
                            )
                            if (host.platform != SettingsPlatform.ANDROID) {
                                add(Res.string.enable_song_cache)
                            }
                            if (host.platform == SettingsPlatform.ANDROID) {
                                addAll(
                                    listOf(
                                        Res.string.song_cache_location,
                                        Res.string.song_cache_directory,
                                        Res.string.music_video_quality,
                                    ),
                                )
                            }
                            if (host.platform == SettingsPlatform.DESKTOP) {
                                add(Res.string.music_video_cache)
                            }
                            if (host.platform == SettingsPlatform.ANDROID || host.platform == SettingsPlatform.DESKTOP) {
                                addAll(
                                    listOf(
                                        Res.string.change_folder,
                                        Res.string.clear_music_video_cache,
                                        Res.string.animated_artwork_cache,
                                        Res.string.max_animated_artwork_cache_size,
                                        Res.string.clear_animated_artwork_cache,
                                    ),
                                )
                            }
                        }
                    }

                    SettingsPageId.SYNC -> {
                        listOf(
                            Res.string.hub_connect_title,
                            Res.string.hub_sync_now,
                            Res.string.hub_disconnect,
                        )
                    }

                    SettingsPageId.YOUTUBE_ACCOUNT -> {
                        listOf(
                            Res.string.ytm_account_import,
                            Res.string.ytm_account_downloads,
                            Res.string.ytm_account_full,
                            Res.string.ytm_account_sign_in,
                            Res.string.ytm_account_import_now,
                        )
                    }

                    SettingsPageId.BACKUP_RESTORE -> {
                        listOf(
                            Res.string.action_backup,
                            Res.string.action_restore,
                            Res.string.playlist_imports_title,
                            Res.string.import_provider_spotify,
                            Res.string.import_provider_apple_music,
                            Res.string.import_provider_deezer,
                            Res.string.import_provider_tidal,
                            Res.string.import_provider_amazon,
                            Res.string.import_provider_youtube,
                        )
                    }

                    SettingsPageId.ANDROID_AUTO -> {
                        listOf(
                            Res.string.android_auto_pinned_playlists,
                            Res.string.android_auto_pinned_playlist_mode,
                            Res.string.android_auto_quick_add_playlist,
                        )
                    }

                    SettingsPageId.UPDATES -> {
                        listOf(
                            Res.string.updates_auto_check,
                            Res.string.updates_notifications,
                            Res.string.updates_changelogs,
                            Res.string.updates_check,
                        )
                    }

                    SettingsPageId.EQUALIZER -> {
                        listOf(
                            Res.string.metroeq_presets,
                            Res.string.metroeq_profiles,
                            Res.string.equalizer_create_custom,
                            Res.string.import_profile,
                            Res.string.eq_wizard,
                            Res.string.import_from_file,
                        )
                    }

                    SettingsPageId.DEVTOOLS -> {
                        buildList {
                            if (host.platform != SettingsPlatform.IOS) {
                                addAll(
                                    listOf(
                                        Res.string.crash_logs,
                                        Res.string.device_connect_title,
                                    ),
                                )
                            }
                            addAll(
                                listOf(
                                    Res.string.devtools_playback_client,
                                    Res.string.devtools_playback_client_automatic,
                                    Res.string.devtools_playback_client_sabr_first,
                                ),
                            )
                            if (host.platform == SettingsPlatform.ANDROID) {
                                addAll(
                                    listOf(
                                        Res.string.devtools_playback_benchmark_title,
                                        Res.string.devtools_playback_direct_clients,
                                        Res.string.devtools_playback_sabr_clients,
                                    ),
                                )
                            }
                        }
                    }

                    SettingsPageId.ABOUT -> {
                        listOf(Res.string.credits_license_name)
                    }

                    else -> {
                        emptyList()
                    }
                }
            builder.customPage(id, title, subtitle, icon, tone, labels.map { stringResource(it) })
        }
    }

    customPage(
        SettingsPageId.EQUALIZER,
        stringResource(Res.string.metroeq),
        stringResource(Res.string.settings_equalizer_overview),
        HikariIcons.Outlined.BarChart,
        SettingsTone.PURPLE,
    )
    customPage(
        SettingsPageId.ANDROID_AUTO,
        stringResource(Res.string.android_auto_title),
        stringResource(Res.string.settings_android_auto_overview),
        HikariIcons.Outlined.Settings,
        SettingsTone.ORANGE,
    )
    customPage(
        SettingsPageId.STORAGE,
        stringResource(Res.string.storage),
        host.storageSummary,
        HikariIcons.Outlined.Storage,
        SettingsTone.GOLD,
    )
    customPage(
        SettingsPageId.SYNC,
        stringResource(Res.string.hub_title),
        stringResource(Res.string.hub_overview),
        HikariIcons.Outlined.Sync,
        SettingsTone.BLUE,
    )
    customPage(
        SettingsPageId.SPOTIFY_ACCOUNT,
        stringResource(Res.string.spotify_account_title),
        stringResource(Res.string.spotify_account_overview),
        HikariIcons.Outlined.AccountCircle,
        SettingsTone.ROSE,
    )
    customPage(
        SettingsPageId.YOUTUBE_ACCOUNT,
        stringResource(Res.string.ytm_account_title),
        stringResource(Res.string.ytm_account_overview),
        HikariIcons.Outlined.AccountCircle,
        SettingsTone.ROSE,
    )
    customPage(
        SettingsPageId.BACKUP_RESTORE,
        stringResource(Res.string.backup_restore_title),
        stringResource(Res.string.settings_backup_restore_description),
        HikariIcons.Outlined.SettingsBackupRestore,
        SettingsTone.GOLD,
    )
    customPage(
        SettingsPageId.UPDATES,
        stringResource(Res.string.settings_updates_title),
        settingsPageSubtitle(stringResource(Res.string.settings_updates_overview), host.updateSummary),
        HikariIcons.Outlined.Update,
        SettingsTone.NEUTRAL,
    )
    customPage(
        SettingsPageId.DEVTOOLS,
        stringResource(Res.string.devtools_title),
        stringResource(Res.string.settings_devtools_overview),
        HikariIcons.Outlined.Settings,
        SettingsTone.NEUTRAL,
    )
    customPage(
        SettingsPageId.ABOUT,
        stringResource(Res.string.settings_about_title),
        stringResource(Res.string.settings_about_overview),
        HikariIcons.Outlined.Info,
        SettingsTone.NEUTRAL,
    )
    customPage(
        SettingsPageId.UPDATE_DETAILS,
        stringResource(Res.string.updates_title),
        stringResource(Res.string.settings_release_overview),
        HikariIcons.Outlined.Update,
        SettingsTone.NEUTRAL,
    )
    customPage(
        SettingsPageId.PLAYBACK_BENCHMARK,
        stringResource(Res.string.devtools_playback_benchmark_title),
        stringResource(Res.string.devtools_playback_benchmark_description),
        HikariIcons.Outlined.Settings,
        SettingsTone.NEUTRAL,
    )
    customPage(
        SettingsPageId.SUPPORTED_LINKS,
        stringResource(Res.string.settings_open_supported_links_title),
        stringResource(Res.string.settings_supported_links_overview),
        HikariIcons.Outlined.AddLink,
        SettingsTone.BLUE,
    )

    builder.rootGroup(
        stringResource(Res.string.settings_interface),
        SettingsPageId.APPEARANCE,
        SettingsPageId.CONTENT,
    )
    builder.rootGroup(
        stringResource(Res.string.settings_playback),
        SettingsPageId.PLAYER,
        SettingsPageId.LYRICS,
    )
    builder.rootGroup(stringResource(Res.string.settings_privacy_security), SettingsPageId.PRIVACY)
    builder.rootGroup(
        stringResource(Res.string.settings_storage_data),
        *listOf(SettingsPageId.SYNC, SettingsPageId.YOUTUBE_ACCOUNT, SettingsPageId.SPOTIFY_ACCOUNT, SettingsPageId.STORAGE, SettingsPageId.BACKUP_RESTORE)
            .filter {
                it in host.availablePages
            }.toTypedArray(),
    )
    builder.rootGroup(
        stringResource(Res.string.settings_application_about),
        *listOf(
            SettingsPageId.UPDATES,
            SettingsPageId.ANDROID_AUTO,
            SettingsPageId.SUPPORTED_LINKS,
            SettingsPageId.ABOUT,
            SettingsPageId.DEVTOOLS,
        ).filter { it in host.availablePages }
            .toTypedArray(),
    )
    return organizeSettingsRegistry(builder.build())
}
