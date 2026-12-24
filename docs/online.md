# Online music in Nova

**Online → Songs** searches the [iTunes song catalog](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/Searching.html) for title, artist, album and duration without an account. Press Search or Enter to submit. The regular search box searches your own library. Its **Search online** button sends the current query to iTunes.

Choose **YouTube Music** or **Spotify** beside a song to open that service and choose playback there. The buttons marked with arrows leave Nova. A title and artist search may return a different recording. Spotify results with track IDs link to the track page. **Play my copy** plays a matching local or connected file in Nova. Matches use title, credits, version, duration when available, and album for disambiguation. YouTube channel names and artist names may differ.

Service connections are optional. Nova keeps keys and tokens in memory for the app process. Disconnect from **Settings → Music connections**. Android can keep its playback service running after you leave the screen. Provider web sessions use your browser or the provider's app.

## Spotify

- **Without signing in**, open Online → Spotify and submit a search to Spotify, or choose **Import Spotify JSON**. Select a Playlist or YourLibrary JSON file from your unzipped [Spotify account data](https://support.spotify.com/us/article/understanding-my-data/), up to 8 MiB. The file is parsed locally. Select a list to review and import the matching songs. Other export formats may differ.
- **For in-app results**, register a Spotify developer app with the Web API enabled. Add the exact [redirect URI](https://developer.spotify.com/documentation/web-api/concepts/redirect_uri) `http://127.0.0.1:43821/callback`. Choose **Connect Spotify**, enter the public client ID and approve in the browser on this device. Return to Nova within three minutes. Do not enter a password or client secret in Nova.
- The [PKCE flow](https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow) requests read access to saved tracks, private playlists and collaborative playlists. Use [Search](https://developer.spotify.com/documentation/web-api/reference/search), Liked Songs or Playlists. Account and app eligibility can restrict [playlist access](https://developer.spotify.com/documentation/web-api/reference/get-playlists-items). Select **Load more** to include further pages before importing. Nova saves local matches in order, with duplicates. Unavailable items, podcasts and session-only links are excluded from saved playlists.

## YouTube Music

**Open** searches the official YouTube Music service directly. For in-app results, enable YouTube Data API v3 on your Google Cloud project and restrict your API key to that API. Choose **Add API key** under Online → YouTube Music. Nova uses [music-category video search](https://developers.google.com/youtube/v3/docs/search/list) and [public playlist items](https://developers.google.com/youtube/v3/docs/playlistItems/list). Each request uses project quota. Paste a public playlist link or ID to browse. Results come from YouTube and can differ from the YouTube Music catalog. Personal YouTube account feeds, cookie extraction, protected audio extraction and service downloads are outside this integration.

## Play online files directly in Nova

Choose **Online → My files → Connect my files**. Connect your own read-only HTTPS WebDAV folder or a UTF-8 M3U/M3U8 file playlist with no login prompt. Only use shares you are authorized to play. Use the final URL without embedded credentials. Do not expose private folders publicly just for Nova. A private network and an HTTPS share accessible from that network can be used.

Nova lists up to 500 supported files or folders per request. Search this folder by title, artist or extension. Use **Play**, **Play all** or **Add all**. These links last for the session. WebDAV expects a Depth 1 PROPFIND response. Playlists accept audio URLs in the same HTTPS folder or its descendants. The listing client rejects redirects, cross-origin references and adaptive HLS manifests. Playback requires the media server to allow the file requests separately. Downloads can be started manually from track options.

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
