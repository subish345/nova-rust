package com.music.nova.download

import android.content.ContentValues
import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.database.sqlite.SQLiteOpenHelper
import androidx.core.database.sqlite.transaction
import kotlinx.serialization.json.Json

/** One row per catalogue id. Several ids can point to the same audio file. */
internal class OfflineLibrary(context: Context) :
    SQLiteOpenHelper(context, "nova-offline.db", null, 1) {
    private val json = Json { ignoreUnknownKeys = true }
    override fun onCreate(db: SQLiteDatabase) {
        db.execSQL("""CREATE TABLE tracks (
            id TEXT PRIMARY KEY NOT NULL, uri TEXT NOT NULL, title TEXT, artist TEXT,
            album TEXT, format TEXT, added INTEGER, metadata TEXT)""")
        db.execSQL("CREATE INDEX tracks_uri ON tracks(uri)")
        db.execSQL("CREATE INDEX tracks_added ON tracks(added DESC)")
        db.execSQL("CREATE TABLE library (generation TEXT PRIMARY KEY NOT NULL)")
    }
    override fun onUpgrade(db: SQLiteDatabase, oldVersion: Int, newVersion: Int) =
        error("Unknown offline library version: $oldVersion")

    data class Snapshot(
        val files: Map<String, String>,
        val metadata: Map<String, SavedSongMetadata>,
    )

    fun load(generation: String?): Snapshot? {
        generation ?: return null
        val db = readableDatabase
        db.rawQuery("SELECT generation FROM library", null).use {
            if (!it.moveToFirst() || it.getString(0) != generation) return null
        }
        val files = linkedMapOf<String, String>()
        val songs = linkedMapOf<String, SavedSongMetadata>()
        db.rawQuery("SELECT id, uri, metadata FROM tracks ORDER BY rowid", null).use {
            while (it.moveToNext()) {
                val id = it.getString(0)
                files[id] = it.getString(1)
                if (!it.isNull(2)) songs[id] = json.decodeFromString(SavedSongMetadata.serializer(), it.getString(2))
            }
        }
        return Snapshot(files, songs)
    }

    fun save(before: Snapshot?, after: Snapshot, generation: String) {
        writableDatabase.transaction {
            if (before == null) delete("tracks", null, null)
            else for (id in before.files.keys - after.files.keys) delete("tracks", "id=?", arrayOf(id))
            for ((id, uri) in after.files) {
                val song = after.metadata[id]
                if (before?.files?.get(id) == uri && before.metadata[id] == song) continue
                val row = ContentValues().apply {
                    put("id", id)
                    put("uri", uri)
                    put("title", song?.title)
                    put("artist", song?.artist)
                    put("album", song?.albumName)
                    put("format", song?.downloadFormat)
                    put("added", song?.dateAddedSeconds)
                    put("metadata", song?.let { json.encodeToString(SavedSongMetadata.serializer(), it) })
                }
                insertWithOnConflict("tracks", null, row, SQLiteDatabase.CONFLICT_REPLACE).also { check(it != -1L) }
            }
            delete("library", null, null)
            execSQL("INSERT INTO library VALUES (?)", arrayOf(generation))
        }
    }
}
