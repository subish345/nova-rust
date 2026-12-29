package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust

/** One JNI call per file. All text offsets count UTF-16 units, as in LyricSyllable. */
internal object LyricsRust {
    private external fun render(enhanced: Boolean, metadata: LongArray, text: CharArray): CharArray?

    fun write(lines: List<LyricLine>, enhanced: Boolean): String? =
        NovaRust.runOrNull("lyrics") {
            val input = Input(enhanced)
            for (line in lines) input.add(line)
            render(enhanced, input.metadata(), input.text.toString().toCharArray())?.concatToString()
        }

    // Wire format shared with rust/src/lyrics.rs. The two buffers are consumed
    // in lockstep, so arbitrary text (including NULs) needs no escaping.
    private class Input(val enhanced: Boolean) {
        val text = StringBuilder()
        private var fields = LongArray(64)
        private var size = 0

        fun metadata(): LongArray = fields.copyOf(size)

        private fun field(value: Long) {
            if (size == fields.size) fields = fields.copyOf(size * 2)
            fields[size++] = value
        }

        private fun string(value: String) {
            field(value.length.toLong())
            text.append(value)
        }

        fun add(line: LyricLine) {
            field(if (line.alignment == LyricAlignment.End) 1L else 0L)
            voice(line)
            val answer = line.background
            field(if (answer == null) 0L else 1L)
            if (answer != null) voice(answer)
        }

        private fun voice(line: LyricLine) {
            field(line.timeMs)
            field(if (enhanced) line.endMs else line.timeMs)
            string(line.text)
            field(if (enhanced) line.words.size.toLong() else 0L)
            if (!enhanced) return
            for (word in line.words) {
                field(word.startMs)
                field(word.endMs)
                string(word.text)
                field(word.syllables.size.toLong())
                for (part in word.syllables) {
                    field(part.startMs)
                    field(part.startChar.toLong())
                    field(part.endChar.toLong())
                }
            }
        }
    }
}
