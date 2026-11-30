/**
 * Hikari Music, GPL-3.0
 */

package io.github.shizum4.hikarimusic.shared.takeout

import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toInstant
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.time.Instant

/**
 * A Google Takeout of YouTube and YouTube Music: library songs (imported as likes), playlists and
 * the YouTube Music part of the watch history. The PC reads the same files in
 * desktop/crates/music/src/takeout.rs. File names are translated per account language, so files
 * are recognised by their contents.
 */
object Takeout {
    data class Song(
        val id: String,
        val title: String,
        val artist: String,
        val album: String = "",
    )

    data class Playlist(
        val title: String,
        val ids: List<String>,
    )

    data class Play(
        val song: Song,
        val at: Long,
    )

    data class Data(
        val likes: List<Song>,
        val playlists: List<Playlist>,
        /** Newest first. */
        val plays: List<Play>,
    )

    /** [files] maps each file's path inside the Takeout to its text. */
    fun parse(files: Map<String, String>): Data {
        val likes = mutableListOf<Song>()
        val titles = mutableListOf<String>()
        val playlistFiles = mutableListOf<Pair<String, List<List<String>>>>()
        val plays = mutableListOf<Play>()
        for ((path, text) in files) {
            when (path.substringAfterLast('.').lowercase()) {
                "csv" -> {
                    val rows = csv(text)
                    val header = rows.firstOrNull() ?: continue
                    when {
                        "Song Title" in header -> likes += library(rows)
                        "Playlist Title (Original)" in header -> titles += playlistTitles(rows)
                        header.firstOrNull() == "Video ID" -> playlistFiles += path to rows
                        else -> rows.indexOfFirst { it.firstOrNull() == "Video ID" }.takeIf { it >= 0 }?.let { playlistFiles += path to rows.drop(it) }
                    }
                }
                "html" -> if ("music.youtube.com/watch?v=" in text) plays += historyHtml(text)
                "json" -> if ("music.youtube.com/watch?v=" in text) plays += historyJson(text)
            }
        }
        val playlists =
            playlistFiles.mapNotNull { (path, rows) ->
                val stem = path.substringAfterLast('/').substringBeforeLast('.').removeSuffix("-videos")
                val title = titles.firstOrNull { sanitized(it) == stem } ?: stem
                // Watch later holds YouTube videos saved for later, not music.
                if (title == "Watch later") return@mapNotNull null
                val ids = rows.drop(1).mapNotNull { it.firstOrNull()?.trim()?.takeIf(::isVideoId) }
                ids.takeIf { it.isNotEmpty() }?.let { Playlist(title, it) }
            }
        return Data(likes, playlists, plays.sortedByDescending { it.at })
    }

    private val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")

    private fun isVideoId(id: String) = VIDEO_ID.matches(id)

    /** Takeout replaces characters a file name cannot hold with `_`. */
    private fun sanitized(title: String) = title.map { if (it in "'\"/\\:*?<>|") '_' else it }.joinToString("")

    private fun library(rows: List<List<String>>): List<Song> {
        val header = rows[0]
        val id = header.indexOf("Video ID")
        val title = header.indexOf("Song Title")
        val album = header.indexOf("Album Title")
        val artists = header.indices.filter { header[it].startsWith("Artist Name") }
        return rows.drop(1).mapNotNull { row ->
            fun get(i: Int) = row.getOrNull(i).orEmpty()
            // Takeout puts a space before ids that start with `-`, so a spreadsheet does not read them as formulas.
            val videoId = get(id).trim()
            if (!isVideoId(videoId)) return@mapNotNull null
            Song(videoId, get(title), artists.map(::get).filter(String::isNotEmpty).joinToString(", "), get(album))
        }
    }

    private fun playlistTitles(rows: List<List<String>>): List<String> {
        val title = rows[0].indexOf("Playlist Title (Original)")
        return rows.drop(1).mapNotNull { it.getOrNull(title)?.takeIf(String::isNotEmpty) }
    }

    /** RFC 4180 rows: quoted fields may hold commas, doubled quotes and newlines. */
    fun csv(text: String): List<List<String>> {
        val rows = mutableListOf<List<String>>()
        var row = mutableListOf<String>()
        val field = StringBuilder()
        var quoted = false
        val chars = text.removePrefix("﻿")
        var i = 0
        fun endRow() {
            row += field.toString()
            field.clear()
            if (row.any(String::isNotEmpty)) rows += row
            row = mutableListOf()
        }
        while (i < chars.length) {
            val c = chars[i]
            when {
                quoted && c == '"' && chars.getOrNull(i + 1) == '"' -> {
                    field.append('"')
                    i++
                }
                quoted && c == '"' -> quoted = false
                quoted -> field.append(c)
                c == '"' -> quoted = true
                c == ',' -> {
                    row += field.toString()
                    field.clear()
                }
                c == '\r' -> {}
                c == '\n' -> endRow()
                else -> field.append(c)
            }
            i++
        }
        endRow()
        return rows
    }

    private const val LINK = "<a href=\"https://music.youtube.com/watch?v="

    private fun historyHtml(text: String): List<Play> =
        text.split("<div class=\"outer-cell").mapNotNull { cell ->
            val start = cell.indexOf(LINK).takeIf { it >= 0 } ?: return@mapNotNull null
            var rest = cell.substring(start + LINK.length)
            val id = rest.take(11).takeIf(::isVideoId) ?: return@mapNotNull null
            rest = rest.substringAfter("\">", "")
            val title = rest.substringBefore("</a><br>")
            rest = rest.substringAfter("</a><br>", "")
            val artist =
                if (rest.startsWith("<a href=\"")) {
                    val name = rest.substringAfter("\">").substringBefore("</a><br>")
                    rest = rest.substringAfter("</a><br>", "")
                    name
                } else {
                    ""
                }
            val at = parseWhen(unescape(rest.substringBefore("<br>"))) ?: return@mapNotNull null
            Play(Song(id, unescape(title), topic(unescape(artist))), at)
        }

    private fun historyJson(text: String): List<Play> =
        Json.parseToJsonElement(text).jsonArray.mapNotNull { element ->
            val item = element as? JsonObject ?: return@mapNotNull null
            val url = item["titleUrl"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
            val id = url.substringAfter("watch?v=", "").take(11).takeIf(::isVideoId) ?: return@mapNotNull null
            val title = item["title"]?.jsonPrimitive?.contentOrNull?.substringAfter(' ') ?: return@mapNotNull null
            val artist = item["subtitles"]?.jsonArray?.firstOrNull()?.jsonObject?.get("name")?.jsonPrimitive?.contentOrNull.orEmpty()
            val at = item["time"]?.jsonPrimitive?.contentOrNull?.let { runCatching { Instant.parse(it).toEpochMilliseconds() }.getOrNull() } ?: return@mapNotNull null
            Play(Song(id, title, topic(artist)), at)
        }

    /** `Artist - Topic` is YouTube's auto-generated artist channel. */
    private fun topic(channel: String) = channel.removeSuffix(" - Topic")

    private fun unescape(text: String) =
        text
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace(' ', ' ')
            .replace(' ', ' ')

    private val MONTHS = listOf("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
    private val ZONES =
        mapOf(
            "UTC" to 0, "GMT" to 0, "EST" to -5, "EDT" to -4, "CST" to -6, "CDT" to -5, "MST" to -7,
            "MDT" to -6, "PST" to -8, "PDT" to -7, "JST" to 9, "KST" to 9, "CET" to 1, "CEST" to 2,
        )

    /** `Nov 28, 2026, 10:16:39 PM EST` (English Takeout). Unknown zones count as UTC. */
    internal fun parseWhen(text: String): Long? {
        val parts = text.split(' ', ',').filter(String::isNotEmpty)
        if (parts.size < 6) return null
        val month = MONTHS.indexOf(parts[0]).takeIf { it >= 0 }?.plus(1) ?: return null
        val clock = parts[3].split(':').map { it.toIntOrNull() ?: return null }
        if (clock.size < 2) return null
        var hour = clock[0]
        when (parts[4]) {
            "AM" -> if (hour == 12) hour = 0
            "PM" -> if (hour != 12) hour += 12
            else -> return null
        }
        val local =
            runCatching {
                LocalDateTime(parts[2].toInt(), month, parts[1].toInt(), hour, clock[1], clock.getOrElse(2) { 0 })
            }.getOrNull() ?: return null
        val offsetHours = ZONES[parts[5]] ?: 0
        return local.toInstant(TimeZone.UTC).toEpochMilliseconds() - offsetHours * 3_600_000L
    }
}
