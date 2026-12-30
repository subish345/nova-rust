# Search and discovery in Nova 0.5.0

Use the header or **Search** in the navigation bar. The same field handles songs, artists, albums and public playlist links. Ready to play combines local files and usable streams. On device limits results to local files and bundled music. Catalog rows only play matching recordings. Add copy opens a local picker. Playlist imports keep available matches only.

## Network and privacy

**Search online as I type** is on by default. After a short pause Nova sends partial terms to enabled search services, including YouTube Music, iTunes, Wikimedia Commons and connected providers. Turn it off for manual submission or select **On device** before typing. Home checks public feeds on entry, resume and every 30 minutes while visible. The app keeps a bounded public query cache in memory and saves regional release snapshots locally. Public metadata can be stale or unavailable. A transient network failure gets one retry in the public feed client. Personalization uses an on-device content-based model over plays, likes, dislikes, artist, album and genre. It does not send a listening profile to a remote model.

## Source map

| Source | What Nova uses |
| --- | --- |
| YouTube Music | Native Rust guest InnerTube search and browse for songs, playlists, albums and releases. The [Python project](https://github.com/tombulled/innertube) uses this API family. Nova has no Python dependency, Google sign-in, cookies or stream resolver. |
| Spotify | Public playlist metadata from embed pages. Home includes Global, India and Today's Top Hits by default. Change all three under Edit Spotify picks. Private features still require authorization. |
| iTunes and Apple Music | [Public metadata search](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/Searching.html) and regional chart entries sorted by release date. |
| Wikimedia Commons | Built-in index plus best-effort live public-domain searches for historical recordings dated before 1923. |
| Nova Sessions | Bundled originals and a hosted XSPF playlist in this repository. |
| Jellyfin, Emby, WebDAV | Connect a server you use. No shared accounts. For Emby enter the HTTPS API base, including /emby/ where applicable. Server addresses can be remembered separately. Credentials are session-only. |
| HTTPS folders and playlists | Read-only WebDAV, simple HTTPS directory listings, M3U and XSPF. Insecure HTTP is excluded. |

YouTube Music guest responses and Spotify public page formats are unofficial and may change. The app fetches metadata directly. The GitHub discovery check tests the guest clients without providing a proxy or hosting music. The optional YouTube Data API key and Spotify client settings below are advanced tools only.

## Connect devices

Open **Listen together**, enter your Nova server address and host a room. Copy its invitation and paste the full URL into the join field on another device. Review the host and join. A code plus server address also works. Playback commands and song details are synchronized. Each device needs its own audio. This does not transfer files or sync accounts.

## Your music servers

Choose **Music servers** in Settings. Connect only music you are authorized to use. Both private library types require a trusted HTTPS endpoint with no embedded credentials. Self-signed certificates may not be recognized.

- **Jellyfin** takes the server base URL including any reverse proxy prefix and a personal username and password. Use the Jellyfin tab to search only this account. The server returns pages of up to 100 songs and the app indexes those results for this session. Nova requests original audio files. Playback depends on server permissions and codec support. Downloads are disabled unless the account policy expressly allows them.
- **Private WebDAV** takes a folder URL, username and app password for a server that supports Basic authentication over TLS. Use a dedicated read-only account. The scan is bounded like the public WebDAV scan. Private requests reject redirects. Use the final folder address.
- **Disconnect** under Music servers removes the live index and credentials. Jellyfin sign-out is attempted on the server. If it fails, revoke the session in Jellyfin. Native playback receives authorization headers only for tracks registered by the connected server. Downloaded copies and local listening statistics remain on the device.
- **Catalog region** controls search and charts. Choose **Explore → Top songs** or use the artist and disc icons next to catalog results to browse related music. **Add a copy** imports an authorized recording from a file picker. If metadata is ambiguous, Nova lets you choose manually.

## Additional controls

Sound includes an optional silence skip switch. Room playback disables silence skipping. Playback details report what the app can observe. The physical endpoint is unverified. Playback history includes monthly Replay listening time recorded from this version onward. The statistics page lets you copy a summary. Clearing history clears Replay.

In Lyrics, **Translate** sends the selected song's lyric text to a LibreTranslate-compatible HTTPS endpoint you specify and confirm. The request uses an array of strings and auto-detection. Choose the translation language in Settings. The server must support that language and accept translation without a key. Original timestamps remain authoritative. The client discards stale results and limits work to two concurrent batches and twelve in-memory cached translations. A request already sent may finish. No server is contacted until you choose this action.

**Check for updates** in Settings requests the latest release metadata from GitHub. It can copy the release address. Installation is manual.

## Built-in recordings

**Search** opens the combined collection. Type **Grieg**, **Chopin nocturne** or **Goldberg Variations**, then tap a song. Use the Online filter to save a narrowed selection of up to 100 tracks as an offline playlist. Nova prefers an existing download on subsequent plays. Hide the extra home row in **Settings → Home and library → Stream in Nova**.

Of the 313 built-in streams, 299 come from the [Musopen Kickstarter Project](https://commons.wikimedia.org/wiki/Category:Musopen_Kickstarter_Project) and [Set Chopin Free](https://commons.wikimedia.org/wiki/Category:Set_Chopin_Free). The other 14 are historical recordings, including Indian vocals, jazz and blues. [The index](../apps/ui/heritage.json) lists the Commons page ID for each recording. Use the number in place of 74272683 in [this example](https://commons.wikimedia.org/?curid=74272683). Nova ships metadata only. Playing or downloading a recording uses Wikimedia Commons' MP3 transcode over HTTPS. No account, provider API key or web player is involved. The host receives normal connection information, including the listener’s IP address. Availability and buffering depend on the host and network.

Each entry in [the index](../apps/ui/recordings.json) includes the composer, performer and Wikimedia Commons page number. Open `https://commons.wikimedia.org/?curid=PAGE` using that number for the original file description, credits and rights details. [In the Hall of the Mountain King](https://commons.wikimedia.org/?curid=155121287) is one example. The [metadata importer](../scripts/recordings.py) selects only FLAC sources marked Public domain, pd and Copyrighted=False with an HTTPS MP3 derivative. Review changes to the collection and its rights before shipping a new index.

## Spotify

Select **Playlist link** after connecting to enter an open.spotify.com playlist URL, Spotify playlist URI or ID. Access depends on account permissions. Import saves matching local copies in playlist order.

- **Without signing in**, open Settings → Advanced provider tools → Spotify and choose **Import Spotify JSON**. Select a Playlist or YourLibrary JSON file from your unzipped [Spotify account data](https://support.spotify.com/us/article/understanding-my-data/), up to 8 MiB. The file is parsed locally. Select a list to review and import the matching songs. Other export formats may differ.
- **For in-app results**, register a Spotify developer app with the Web API enabled. Add the exact [redirect URI](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri) `http://127.0.0.1:43821/callback`. Choose **Connect Spotify**, enter the public client ID and approve in the browser on this device. Return to Nova within three minutes. Do not enter a password or client secret in Nova.
- The [PKCE flow](https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow) requests read access to saved tracks, private playlists and collaborative playlists. Use [Search](https://developer.spotify.com/documentation/web-api/reference/search), Liked Songs or Playlists. Account and app eligibility can restrict [playlist access](https://developer.spotify.com/documentation/web-api/reference/get-playlists-items). Select **Load more** to include further pages before importing. Nova saves local matches in order, with duplicates. Unavailable items, podcasts and session-only links are excluded from saved playlists.

## YouTube Music

For in-app results, enable YouTube Data API v3 on your Google Cloud project and restrict your API key to that API. Choose **Add API key** under Settings → Advanced provider tools → YouTube Music. Nova uses [music-category video search](https://developers.google.com/youtube/v3/docs/search/list) and [public playlist items](https://developers.google.com/youtube/v3/docs/playlistItems/list). Each request uses project quota. Paste a public playlist link or ID to browse. Results come from YouTube and can differ from the YouTube Music catalog. Personal YouTube account feeds, cookie extraction, protected audio extraction and service downloads are outside this integration.

## Play online files directly in Nova

Choose **Settings → Advanced provider tools → Files → Connect my files**. Connect your own read-only HTTPS WebDAV folder or a UTF-8 M3U/M3U8 or XSPF file playlist with no login prompt. Only use shares you are authorized to play. Use the final URL without embedded credentials. Do not expose private folders publicly just for Nova. A private network and an HTTPS share accessible from that network can be used.

Nova lists up to 500 supported files or folders per request. Search this folder by title, artist or extension. Use **Play**, **Play all** or **Add all**. These links last for the session. WebDAV expects a Depth 1 PROPFIND response. Playlists accept audio URLs in the same HTTPS folder or its descendants. The listing client rejects redirects, cross-origin references and adaptive HLS manifests. Playback requires the media server to allow the file requests separately. Downloads can be started manually from track options.

### Offline playlists

In Play now, choose Online, filter to 100 songs or fewer and select **Save offline**. Check the song count and name the playlist. These are manual foreground transfers of files from your own library. The per-file limit is 256 MiB. On Android you can limit download starts to Wi-Fi. Stop finishes the current file. Running the same selection again reuses downloaded files and creates a new playlist. Nova stores opaque source IDs for deduplication. A changed URL may create another copy.

An example playlist for the included samples, if you host them yourself

```m3u
#EXTM3U
#EXTINF:74,Ivy North - Soft Bloom
1.mp3
#EXTINF:60,Kaia Vale - In Motion
2.mp3
```

## ListenBrainz

Sharing is off by default. Connect in **Settings → Music connections** with a [ListenBrainz user token](https://listenbrainz.org/settings/). Enabling shares public listening history. The app validates the token and [submits a listen](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html) for an imported local track at least 30 seconds long after half its duration or four minutes of active playback, whichever comes first. It sends the title, artist, album if available and start time. It skips bundled samples and remote streams. Tracking depends on active UI polling, so background time may be undercounted. Failed submissions are not queued.

## Last.fm

Under **Settings → Music connections**, choose **Connect Last.fm**. Enter your own application key and shared secret, approve access on Last.fm and select **Finish Last.fm sign-in** in Nova. This uses [desktop authorization](https://www.last.fm/api/desktopauth). The application secret stays in memory on this device. Disconnect to clear the session. After connection, the player can share artist, title, album and listening time for imported local tracks. The same playback threshold and polling limits as ListenBrainz apply to scrobbling. In **Settings → Last.fm** you can independently turn off now playing and scrobbling.

## Importing preferences

In **Settings → Niko Music** select a v1 JSON backup up to 8 MiB. Review the supported changes and choose **Apply settings**. **Undo last import** restores those fields during the same session. Nova reads an allowlist of appearance, playback, lyrics, queue and discovery settings. It skips credentials, identity, media paths, server URLs, account data and unsupported settings. This is a settings import only. Keep the original backup private.

Mood shortcuts group your available music by genre, album and title. Avoid recent suggestions suppresses recent entries from discovery. YouTube audio preference filters common video titles and promotes Topic channels on the next search. It cannot identify every music video.
