// ProfileSwap.kt

package com.mochyy.mochymusic.profiles

import android.app.Application
import android.content.Context
import android.util.Log
import com.mochyy.mochymusic.utils.isMainProcess
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

// moves one profile's data out of the app's folders and another's in, at the very start of a launch before anything has a file open; see docs/notes/profiles.md
object ProfileSwap {
    private const val Tag = "ProfileSwap"
    private const val NextName = "next.json"
    private const val JournalName = "swap.json"
    private const val TrashName = "trash"
    private const val IconName = "app_icon.xml"

    // System folders and the profile registry are shared. A staged restore belongs to the profile that requested it.
    private val Fixed = setOf("lib", "code_cache", "profiles")

    /** asks the next start to put [from] away (or throw it out when [drop]) and open [to]; [externalLeftovers] are song folders to delete once it's done */
    fun request(context: Context, from: String, to: String, drop: Boolean, externalLeftovers: List<File> = emptyList()) {
        val json = JSONObject()
            .put("from", from)
            .put("to", to)
            .put("drop", drop)
            .put("leftovers", JSONArray(externalLeftovers.map { it.path }))
        writeAtomically(File(Profiles.root(context), NextName), json.toString())
    }

    /** called first thing in App.attachBaseContext, before any content provider or preference is opened */
    fun applyPending(app: Application) {
        // the crash screen runs in its own process and must never move anything
        if (!isMainProcess(app)) return
        Profiles.load(app)
        val root = Profiles.root(app)
        val journalFile = File(root, JournalName)
        val nextFile = File(root, NextName)
        val journal = readJson(journalFile) ?: readJson(nextFile)?.also {
            // the journal goes down before the request is cleared, so a cut in between still finishes this swap
            writeAtomically(journalFile, it.put("phase", 1).toString())
            nextFile.delete()
        } ?: return
        nextFile.delete()
        val testDriveSwap = listOf(journal.getString("from"), journal.getString("to")).any {
            Profiles.byId(it)?.testDriveFrom != null
        }
        val swapped = runCatching { swap(app, journal, journalFile, testDriveSwap) }
            .onFailure { Log.e(Tag, "Couldn't finish switching profiles", it) }
        // Retry from the journal before opening any of the real profile's files.
        if (testDriveSwap) swapped.getOrThrow()
        if (swapped.isSuccess) emptyTrashLater(app, journal.optJSONArray("leftovers"))
    }

    private fun swap(app: Application, journal: JSONObject, journalFile: File, testDriveSwap: Boolean) {
        val from = journal.getString("from")
        val to = journal.getString("to")
        val drop = journal.optBoolean("drop")
        val data = app.dataDir
        val root = Profiles.root(app)
        val trash = File(root, "$TrashName/${System.nanoTime()}")
        val enteringTestDrive = Profiles.byId(to)?.testDriveFrom == from
        val leavingTestDrive = Profiles.byId(from)?.testDriveFrom == to
        if (from == to) {
            journalFile.delete()
            return
        }

        if (journal.optInt("phase", 1) == 1) {
            // the launcher icon is the phone's, not a profile's, so its setting travels with every switch
            val icon = File(data, "shared_prefs/$IconName")
            val parked = Profiles.parkedDir(app, from)
            if (!leavingTestDrive && !File(parked, "shared_prefs").exists()) {
                if (icon.exists()) icon.copyTo(File(root, IconName), overwrite = true) else File(root, IconName).delete()
            }
            for (entry in data.listFiles().orEmpty()) {
                if (entry.name in Fixed) continue
                // Preserve the original profile’s caches while it is parked for a test drive.
                val keep = !drop && (entry.name != "cache" || enteringTestDrive)
                // one already parked is the real data, and this one what a start after a failed swap made in its place
                val parkedAlready = keep && File(parked, entry.name).exists()
                moveInto(entry, if (keep && !parkedAlready) parked else trash, strict = testDriveSwap)
            }
            writeAtomically(journalFile, journal.put("phase", 2).toString())
        }

        val waiting = Profiles.parkedDir(app, to)
        for (entry in waiting.listFiles().orEmpty()) {
            // anything here of the same name was made by a start that came before this swap finished, the parked one is real
            File(data, entry.name).takeIf { it.exists() }?.let { moveInto(it, trash, strict = testDriveSwap) }
            moveInto(entry, data, strict = testDriveSwap)
        }
        waiting.delete()
        if (!enteringTestDrive) {
            File(root, IconName).takeIf { it.exists() }?.copyTo(
                File(data, "shared_prefs/$IconName").apply { parentFile?.mkdirs() }, overwrite = true,
            )
        }

        if (drop) {
            Profiles.remove(app, from)
            Profiles.deleteAvatars(app, from)
        }
        Profiles.setActive(app, to)
        journalFile.delete()
    }

    // a rename inside the app's own storage: instant, even for gigabytes of downloads; it never deletes, a clash is sorted out by the caller
    private fun moveInto(entry: File, folder: File, strict: Boolean = false) {
        folder.mkdirs()
        if (entry.renameTo(File(folder, entry.name))) return
        val message = "Couldn't move ${entry.name} into ${folder.name}"
        check(!strict) { message }
        Log.w(Tag, message)
    }

    // thrown out data and a deleted profile's songs on a card go away in the background, the app starts without waiting for them
    private fun emptyTrashLater(context: Context, leftovers: JSONArray?) {
        val folders = buildList {
            add(File(Profiles.root(context), TrashName))
            leftovers?.let { for (i in 0 until it.length()) add(File(it.optString(i))) }
        }
        Thread({ folders.forEach { runCatching { it.deleteRecursively() } } }, "ProfileTrash").apply {
            priority = Thread.MIN_PRIORITY
            isDaemon = true
            start()
        }
    }

    /** deletes a closed profile's own folders; the same quiet thread does the work */
    fun deleteParked(context: Context, id: String, externalLeftovers: List<File>) {
        val trash = File(Profiles.root(context), "$TrashName/${System.nanoTime()}")
        Profiles.parkedDir(context, id).takeIf { it.exists() }?.let { moveInto(it, trash) }
        Profiles.deleteAvatars(context, id)
        emptyTrashLater(context, JSONArray(externalLeftovers.map { it.path }))
    }

    private fun readJson(file: File): JSONObject? = runCatching { JSONObject(file.readText()) }.getOrNull()
}
