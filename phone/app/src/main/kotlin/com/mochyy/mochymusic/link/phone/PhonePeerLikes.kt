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
    private class Baseline(val liked: Set<String>, val library: Set<String>)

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
        if (newlyLiked.isEmpty() && unliked.isEmpty() && added.isEmpty() && removed.isEmpty()) return
        val body = JSONObject()
            .put("rows", LinkRows.songRows(db, newlyLiked + added))
            .put("liked", JSONArray(newlyLiked))
            .put("unliked", JSONArray(unliked))
            .put("added", JSONArray(added))
            .put("removed", JSONArray(removed))
        val auth = LinkCredentials(LinkIdentity.id(context), peer.key, LinkSkews.of(peer.id))
        LinkWire.postJson("${LinkWire.baseUrl(address, port)}/changes", auth, body.toString()).use { response ->
            if (!response.isSuccessful) throw IOException("peer turned the changes away (${response.code})")
        }
        save(peer.id, liked, inLibrary)
    }

    // changes just came in from this peer, so what's here now counts as agreed and isn't sent straight back
    @Synchronized
    fun rebase(peerId: String) {
        val db = database.openHelper.readableDatabase
        save(peerId, idSet(db, "SELECT id FROM song WHERE liked = 1"), idSet(db, "SELECT id FROM song WHERE inLibrary IS NOT NULL"))
    }

    // a peer never synced with sends everything it has, a union that loses nothing
    private fun read(peerId: String): Baseline {
        val json = runCatching { JSONObject(file(peerId).readText()) }.getOrNull() ?: return Baseline(emptySet(), emptySet())
        return Baseline(json.optJSONArray("liked").toIdSet(), json.optJSONArray("library").toIdSet())
    }

    private fun save(peerId: String, liked: Set<String>, library: Set<String>) {
        val json = JSONObject().put("liked", JSONArray(liked)).put("library", JSONArray(library))
        file(peerId).apply { parentFile?.mkdirs() }.writeText(json.toString())
    }

    private fun file(peerId: String) = File(File(context.filesDir, "peer_sync"), "${peerId.filter { it.isLetterOrDigit() || it == '-' || it == '_' }}.json")

    private fun idSet(db: SupportSQLiteDatabase, sql: String): Set<String> =
        db.query(sql).use { cursor -> buildSet { while (cursor.moveToNext()) add(cursor.getString(0)) } }

    private fun JSONArray?.toIdSet(): Set<String> =
        this?.let { array -> (0 until array.length()).mapNotNull { array.optString(it).takeIf(String::isNotBlank) }.toSet() } ?: emptySet()
}
