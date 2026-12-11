package com.mochyy.mochymusic.playback

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import androidx.media3.database.DatabaseProvider

internal class HikariMediaDatabase(context: Context) :
    SQLiteOpenHelper(context, FileName, null, 1), DatabaseProvider {
    override fun onCreate(db: SQLiteDatabase) = Unit
    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) = Unit

    companion object {
        const val FileName = "hikari_media_index.db"
    }
}
