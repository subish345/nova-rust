# Online music in Nova

**Online → Play now** filters your playable songs as you type. Search stays on the device. All combines local, sample and connected songs. Online selects remote files. Device selects local copies. Play starts an in-app queue of up to 200 results. The arrow beside each track queues it next.

**Connect library** indexes your HTTPS share for the current session. The scanner follows folders returned by WebDAV up to 80 folders and 3,000 tracks, with 500 items per folder or playlist. Use an M3U or XSPF playlist to provide artist and title metadata. For simple files use filenames such as `Artist - Title.flac`. Refresh adds newly discovered tracks. Restart Nova to drop all session links. Use **Files** for one-folder browsing.

**Online → Catalog** and the library’s **Search online** button send a query to the [iTunes search API](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/Searching.html) for public metadata. Catalog and provider results offer Play when Nova finds an authorized file using title, artist, version and duration when available. Find a copy searches your own collection. No music service app or website opens during playback. A provider account alone does not give Nova the audio.

Service connections are optional. Nova keeps keys and tokens in memory for the app process. Disconnect from **Settings → Music connections**. Android can keep its playback service running after you leave the screen. Provider web sessions use your browser or the provider's app.

## Spotify

- **Without signing in**, open Online → Spotify and choose **Import Spotify JSON**. Select a Playlist or YourLibrary JSON file from your unzipped [Spotify account data](https://support.spotify.com/us/article/understanding-my-data/), up to 8 MiB. The file is parsed locally. Select a list to review and import the matching songs. Other export formats may differ.
- **For in-app results**, register a Spotify developer app with the Web API enabled. Add the exact [redirect URI](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri) `http://127.0.0.1:43821/callback`. Choose **Connect Spotify**, enter the public client ID and approve in the browser on this device. Return to Nova within three minutes. Do not enter a password or client secret in Nova.
- The [PKCE flow](https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow) requests read access to saved tracks, private playlists and collaborative playlists. Use [Search](https://developer.spotify.com/documentation/web-api/reference/search), Liked Songs or Playlists. Account and app eligibility can restrict [playlist access](https://developer.spotify.com/documentation/web-api/reference/get-playlists-items). Select **Load more** to include further pages before importing. Nova saves local matches in order, with duplicates. Unavailable items, podcasts and session-only links are excluded from saved playlists.

## YouTube Music

For in-app results, enable YouTube Data API v3 on your Google Cloud project and restrict your API key to that API. Choose **Add API key** under Online → YouTube Music. Nova uses [music-category video search](https://developers.google.com/youtube/v3/docs/search/list) and [public playlist items](https://developers.google.com/youtube/v3/docs/playlistItems/list). Each request uses project quota. Paste a public playlist link or ID to browse. Results come from YouTube and can differ from the YouTube Music catalog. Personal YouTube account feeds, cookie extraction, protected audio extraction and service downloads are outside this integration.

## Play online files directly in Nova

Choose **Online → Files → Connect my files**. Connect your own read-only HTTPS WebDAV folder or a UTF-8 M3U/M3U8 or XSPF file playlist with no login prompt. Only use shares you are authorized to play. Use the final URL without embedded credentials. Do not expose private folders publicly just for Nova. A private network and an HTTPS share accessible from that network can be used.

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
