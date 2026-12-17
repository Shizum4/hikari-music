// PhonePeerLikes.kt

package com.mochyy.mochymusic.link.phone

import android.content.Context
import androidx.sqlite.db.SupportSQLiteDatabase
import com.mochyy.mochymusic.db.MusicDatabase
import com.mochyy.mochymusic.link.LinkCredentials
import com.mochyy.mochymusic.link.LinkIdentity
import com.mochyy.mochymusic.link.LinkRows
import com.mochyy.mochymusic.link.LinkSkews
import com.mochyy.mochymusic.link.LinkWire
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException

// keeps likes and library songs in step between this device and any other paired device that isn't a tv: each side sends what it changed itself since they last agreed, so a like made on a quest shows on the phone and the other way round
internal class PhonePeerLikes(
    private val context: Context,
    private val database: MusicDatabase,
) {
    private class Baseline(val liked: Set<String>, val library: Set<String>, val playlists: String?)

    // sends this device's own likes and library changes to the peer, nothing goes when nothing changed
    @Synchronized
    fun push(peer: PairedDevice, address: String, port: Int) {
        val db = database.openHelper.readableDatabase
        val baseline = read(peer.id)
        val liked = idSet(db, "SELECT id FROM song WHERE liked = 1")
        val inLibrary = idSet(db, "SELECT id FROM song WHERE inLibrary IS NOT NULL")
        val newlyLiked = liked - baseline.liked
        val unliked = baseline.liked - liked
        val added = inLibrary - baseline.library
        val removed = baseline.library - inLibrary
        val lists = ownPlaylists(db)
        val listsChanged = lists.mark != baseline.playlists
        if (newlyLiked.isEmpty() && unliked.isEmpty() && added.isEmpty() && removed.isEmpty() && !listsChanged) return
        val body = JSONObject()
            .put("rows", LinkRows.songRows(db, newlyLiked + added + if (listsChanged) lists.songIds else emptySet()))
            .put("liked", JSONArray(newlyLiked))
            .put("unliked", JSONArray(unliked))
            .put("added", JSONArray(added))
            .put("removed", JSONArray(removed))
        // the whole list of this device's own playlists goes over when any of them changed, the other side replaces its copies of them
        if (listsChanged) body.put("playlists", lists.json)
        val auth = LinkCredentials(LinkIdentity.id(context), peer.key, LinkSkews.of(peer.id))
        LinkWire.postJson("${LinkWire.baseUrl(address, port)}/changes", auth, body.toString()).use { response ->
            if (!response.isSuccessful) throw IOException("peer turned the changes away (${response.code})")
        }
        save(peer.id, liked, inLibrary, lists.mark)
    }

    // changes just came in from this peer, so what's here now counts as agreed and isn't sent straight back
    @Synchronized
    fun rebase(peerId: String) {
        val db = database.openHelper.readableDatabase
        // only likes and library songs are agreed by what came in, this device's own playlists didn't change
        save(peerId, idSet(db, "SELECT id FROM song WHERE liked = 1"), idSet(db, "SELECT id FROM song WHERE inLibrary IS NOT NULL"), read(peerId).playlists)
    }

    // a peer never synced with sends everything it has, a union that loses nothing
    private fun read(peerId: String): Baseline {
        val json = runCatching { JSONObject(file(peerId).readText()) }.getOrNull() ?: return Baseline(emptySet(), emptySet(), null)
        return Baseline(json.optJSONArray("liked").toIdSet(), json.optJSONArray("library").toIdSet(), json.optString("playlists").takeIf { it.isNotEmpty() })
    }

    private fun save(peerId: String, liked: Set<String>, library: Set<String>, playlists: String?) {
        val json = JSONObject().put("liked", JSONArray(liked)).put("library", JSONArray(library)).put("playlists", playlists.orEmpty())
        file(peerId).apply { parentFile?.mkdirs() }.writeText(json.toString())
    }

    private fun file(peerId: String) = File(File(context.filesDir, "peer_sync"), "${peerId.filter { it.isLetterOrDigit() || it == '-' || it == '_' }}.json")

    private class OwnPlaylists(val json: JSONArray, val mark: String, val songIds: Set<String>)

    // the playlists made on this device (none from youtube music, which every device gets from its own account), not the copies other devices sent here (those start with "pc:"), with their songs in order
    private fun ownPlaylists(db: SupportSQLiteDatabase): OwnPlaylists {
        val json = JSONArray()
        val songIds = HashSet<String>()
        var sum = 7L
        db.query("SELECT id, name, createdAt FROM playlist WHERE browseId IS NULL AND id NOT LIKE 'pc:%' AND id NOT IN ('LP_LIKED', 'LP_DOWNLOADED') ORDER BY id").use { lists ->
            while (lists.moveToNext()) {
                val id = lists.getString(0)
                val songs = JSONArray()
                db.query("SELECT songId FROM playlist_song_map WHERE playlistId = ? ORDER BY position", arrayOf<Any?>(id)).use { map ->
                    while (map.moveToNext()) songs.put(map.getString(0).also(songIds::add))
                }
                json.put(JSONObject().put("id", id).put("name", lists.getString(1)).put("createdAt", lists.getLong(2)).put("songIds", songs))
                sum = 31 * sum + id.hashCode()
                sum = 31 * sum + (lists.getString(1)?.hashCode() ?: 0)
                sum = 31 * sum + songs.toString().hashCode()
            }
        }
        return OwnPlaylists(json, java.lang.Long.toHexString(sum), songIds)
    }

    private fun idSet(db: SupportSQLiteDatabase, sql: String): Set<String> =
        db.query(sql).use { cursor -> buildSet { while (cursor.moveToNext()) add(cursor.getString(0)) } }

    private fun JSONArray?.toIdSet(): Set<String> =
        this?.let { array -> (0 until array.length()).mapNotNull { array.optString(it).takeIf(String::isNotBlank) }.toSet() } ?: emptySet()
}
