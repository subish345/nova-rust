package com.music.nova.data.discord

/** No Discord application is registered for this private build. */
object DiscordApplication {
    const val ID = ""
    val enabled: Boolean get() = ID.isNotBlank()
}
