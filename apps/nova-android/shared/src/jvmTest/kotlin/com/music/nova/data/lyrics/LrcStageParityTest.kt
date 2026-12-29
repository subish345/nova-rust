package com.music.nova.data.lyrics

import com.music.nova.rust.NovaRust
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LrcStageParityTest {
    private fun compare(raw: String) {
        assertEquals(LrcLib.parseLrcKotlin(raw), LrcLib.parseLrc(raw), raw.take(150))
        if (System.getProperty("nova.rust.mode") == "required") assertTrue(NovaRust.wasUsed("lrc"))
    }

    @Test
    fun compareMixedClocksAndWordTiming() {
        compare("")
        compare("[01:234:56.789]<R>🌌\r[03:17:1]ب\n[00:04.001]\t[00:02]Test\r\n[00:05.123]")
        compare("[ar:demo]\n[0:02]<0:02.100>🟣 <0:03.15>ok<0:03.50>\n[0:02]x[0:07]y")
        compare("[0:01]α\n[1:00]  [2:00]beta\n[99:999:99.999]end")
        compare("[".repeat(100_000) + "[00:03]tail")
    }

    @Test
    fun compareGeneratedDocuments() {
        val random = Random(100)
        val bodies = listOf("word", "😎", "音符", "a\u0000b", "  ", "", "<R>test", "[00:03]", "<0:04.1>word")
        val gaps = listOf("", "\u00a0", "\t", " ", "\u001c", " x ")
        repeat(400) {
            compare(buildString {
                repeat(random.nextInt(1, 15)) {
                    repeat(random.nextInt(1, 5)) {
                        append('[')
                        if (random.nextBoolean()) append("${random.nextInt(110)}:")
                        append("${random.nextInt(1000)}:${random.nextInt(100)}")
                        if (random.nextBoolean()) append(if (random.nextBoolean()) '.' else ':').append(random.nextInt(1000))
                        append(']').append(gaps.random(random))
                    }
                    append(bodies.random(random)).append(listOf("\r", "\n", "\r\n").random(random))
                }
            })
        }
    }
}
