// the packs that come inside mochy's own apk: they go in on the first start and again when an update brings a newer copy

package com.mochyy.mochymusic.modules.pack

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import timber.log.Timber

internal object PreinstalledPacks {

    // mochy essentials, and the spotify pack, which people have no other way to get since nothing lists it any more
    val AssetPaths = listOf("packs/mochy-essentials.mochypck", "packs/hikari-spotify.mochypck")

    // the apk install this was last looked at for, so a normal start doesn't copy and hash 6 mb again
    private fun checkedKey(assetPath: String) =
        if (assetPath == AssetPaths.first()) "preinstalled_checked_for" else "preinstalled_checked_for_${assetPath.substringAfterLast('/')}"

    /** the bundled pack when it should go in now: missing, or an older preinstalled copy; never over a copy someone added themselves */
    fun due(context: Context, prefs: SharedPreferences, assetPath: String): PreparedPack? {
        val stamp = installStamp(context)
        if (stamp == 0L || prefs.getLong(checkedKey(assetPath), 0L) == stamp) return null
        val saved = MochyPackManager.savedPacks(prefs)
        val prepared = when (val outcome = MochyPackManager.checkPreinstalled(context, assetPath, saved.map { it.packId }.toSet())) {
            is PackCheckOutcome.Ready -> outcome.prepared
            is PackCheckOutcome.Invalid -> {
                // the file in the apk won't change until the next update, so there's no point trying again on every start
                Timber.w("The preinstalled pack didn't pass its checks: %s", outcome.reason)
                markChecked(context, prefs, assetPath)
                return null
            }
        }
        val current = saved.firstOrNull { it.packId == prepared.index.packId }
        val wanted = current == null || (current.preinstalled && !current.packSha256.equals(prepared.packSha256, ignoreCase = true))
        if (!wanted) {
            prepared.stagedFile.delete()
            markChecked(context, prefs, assetPath)
            return null
        }
        return prepared
    }

    /** called once the pack is in, so the next start skips the check */
    fun markChecked(context: Context, prefs: SharedPreferences, assetPath: String) {
        prefs.edit { putLong(checkedKey(assetPath), installStamp(context)) }
    }

    // changes on every install and update of the apk, debug builds included, unlike the version code
    private fun installStamp(context: Context): Long = runCatching {
        context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime
    }.getOrDefault(0L)
}
