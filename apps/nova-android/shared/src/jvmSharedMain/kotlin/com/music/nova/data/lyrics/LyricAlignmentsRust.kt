package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust

/** Coarse JNI bridge for [lineAlignments], interning singer IDs and types in Kotlin. */
internal object LyricAlignmentsRust {
    private const val TYPE_PERSON = 0
    private const val TYPE_GROUP = 1
    private const val TYPE_OTHER = 2
    private const val GROUP_AGENT = "v1000"
    private const val OTHER_AGENT = "v2000"

    fun align(singers: List<String?>, types: Map<String, String>): List<LyricAlignment>? =
        NovaRust.runOrNull("lyric_alignments") {
            val ids = IntArray(singers.size)
            val idMap = HashMap<String, Int>()
            val typeList = ArrayList<Int>()
            for ((index, singer) in singers.withIndex()) {
                if (singer.isNullOrEmpty()) {
                    ids[index] = -1
                    continue
                }
                val existing = idMap[singer]
                if (existing != null) {
                    ids[index] = existing
                } else {
                    val id = typeList.size
                    val resolved = types[singer] ?: when (singer) {
                        GROUP_AGENT -> "group"
                        OTHER_AGENT -> "other"
                        else -> "person"
                    }
                    val code = when (resolved) {
                        "group" -> TYPE_GROUP
                        "other" -> TYPE_OTHER
                        else -> TYPE_PERSON
                    }
                    idMap[singer] = id
                    typeList.add(code)
                    ids[index] = id
                }
            }
            val typesById = IntArray(typeList.size) { typeList[it] }
            val raw = nativeAlign(ids, typesById) ?: return@runOrNull null
            if (raw.size != 1 + singers.size || raw[0].toInt() != 1) return@runOrNull null
            val out = ArrayList<LyricAlignment>(singers.size)
            for (i in 1 until raw.size) {
                when (raw[i].toInt()) {
                    0 -> out.add(LyricAlignment.Start)
                    1 -> out.add(LyricAlignment.End)
                    else -> return@runOrNull null
                }
            }
            out
        }

    private external fun nativeAlign(singerIds: IntArray, typesById: IntArray): ByteArray?
}
