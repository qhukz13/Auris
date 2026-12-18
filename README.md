# Auris

**A personal YouTube Music desktop client for Linux.** Auris opens to your playlists, listening history, recent likes and one set of recommendations. You can change the order, hide sections and pin shortcuts to the music you play most.

Version **0.2.0** adds offline listening, a persistent play queue, illustrated playlist covers and quick queue actions in search. It uses Rust, Tauri 2, WebKitGTK and native GStreamer playback.

**Playback requires a signed-in YouTube Music Premium account.** You can browse while signed out. Auris opens Google's sign-in page in a separate window and respects subscription and access controls.

## What you can do

- **Find music** from the top search bar. Preview results as you type. Use Play next or Add to queue on a song without leaving the search field. Press Enter for full results and filters.
- **Manage your library** with liked songs, saved albums, artists and playlists. Create playlists and add or remove tracks.
- **Plan what plays next** with the two buttons beside each song's duration. The current track is highlighted. Finished tracks stay in place so you can replay them. Drag to reorder the queue or open the full queue to manage tracks.
- **Follow lyrics** by clicking the player artwork. Change the view, source, text size and effects in **Settings → Lyrics**. Defaults are **LRCLIB (LRC)**, **Synced** and **0 ms**.
  - LRCLIB receives the song title and first artist. Automatic selection prefers a saved local file, then the default source. Missing line timing can fall back to word timing or YouTube Music.
  - While a song is playing, use **Song source** to override its provider or **Open LRC** to attach a local file up to 128 KiB. Choose **LRCLIB** for word timing where available. Use **−100 ms** for earlier lyrics or **+100 ms** for later. Click the value to reset. Corrections persist per recording and result.
  - Click a timed line to seek. Scroll to read ahead, then choose **Return to live line**. Plain lyrics scroll manually.
  - [Sources and coverage](LYRICS_PROVIDERS.md) · [Timing diagnostics](LYRICS_DIAGNOSTICS.md) · [Performance](LYRICS_BENCHMARKS.md) · [Implementation research](LYRICS_RESEARCH.md)
- **Make the layout yours** with resizable side panels, a compact sidebar, custom shortcuts, four theme presets and editable keyboard bindings.
- **Listen in the background** with tray controls and MPRIS media keys. Auris restores the queue, playback position, volume and repeat mode when you reopen it.

## Offline listening

Right-click a song or open **More actions → Download for offline listening**. Confirm that you have permission to save it. A toast confirms completion. Open **Downloads** in the sidebar to play a song, play the list or shuffle offline. Use **Remove download** there to delete the local copy. Online playlists and likes stay unchanged.

- Downloading requires a confirmed Premium session and an available audio stream with a known size up to 512 MiB. Transfers run one at a time. Leave Auris running until the save finishes.
- The files live in `$XDG_DATA_HOME/auris/downloads` (usually `~/.local/share/auris/downloads`). They are private to the local profile and scoped to the current signed-in session. Signing out or changing credentials can make previous files inaccessible in the app. Remove downloads before signing out to reclaim space. Local storage is unencrypted.
- Start offline playback from Downloads. Artwork, lyrics, radio, online search and library updates may need a connection. Local playback does not submit play reports.

## Install the Linux release

Download the x86-64 archive and its checksum from [GitHub Releases](https://github.com/qhukz13/Auris/releases/latest). The binary was built on Void Linux with glibc. It uses system WebKitGTK 4.1, GTK 3, GStreamer with audio plugins, and Ayatana AppIndicator. Quit any running copy via the tray first.

```sh
sha256sum -c auris-0.2.0-linux-x86_64.tar.gz.sha256
tar -xzf auris-0.2.0-linux-x86_64.tar.gz
cd auris-0.2.0-linux-x86_64
./install.sh
```

The installer adds Auris to your desktop menu for the current user. You can also run `./auris` directly from the extracted directory.

## Build and run

Install a current stable Rust toolchain with Cargo, Node.js 22.12 or newer with npm, a C/C++ build toolchain and pkg-config. You also need the Linux development libraries for WebKitGTK 4.1, GTK 3 and GStreamer, plus GStreamer plugins for audio playback.

On Void Linux, install the main WebKitGTK and GStreamer development packages with the following command.

```sh
sudo xbps-install -S libwebkit2gtk41-devel gstreamer1-devel gst-plugins-base1-devel
```

Build the UI first. Cargo embeds the generated files in the executable.

```sh
git clone https://github.com/qhukz13/Auris.git
cd Auris
(cd ui && npm ci && npm run build)
cargo build --release -p auris
./target/release/auris
```

To launch Auris from your desktop's application menu, follow the [per-user installation instructions](ui/README.md#build-and-install). They install the executable, icon and launcher under your home directory.

**Closing the window keeps Auris running in the tray.** Choose **tray → Quit** before switching builds. Launching a second instance brings the running window forward.

## First listen

1. Open **Account** and select **Continue with Google**.
2. Search for a song or open **Library**. Select a track to play it.
3. Use **Play next** to put a song immediately after the current track, or **Add to queue** to append it. Open **Play queue** to review the order.
4. Right-click a playlist and choose **Add to shortcuts** for quick access from the sidebar.

| Default key | Action |
| --- | --- |
| Space | Play or pause |
| N / P | Next / previous track |
| Left / Right | Seek backward / forward 10 seconds |
| Ctrl+K | Search recent queries, queue titles and app pages |
| Ctrl+F | Focus local search or the top search bar |
| Q | Toggle the queue |
| Ctrl+, | Open Settings |

## Current limits

- Some tracks have only plain lyrics or no lyrics. Gapless playback and a detached Mini Player are unavailable. Some sorting and bulk actions apply only to loaded tracks.
- Preferences, pins and shortcuts are shared by accounts using the same desktop profile.
- The earlier Refined build used **245 MB** median process-tree memory during playback with the window open. Median cold startup to the first populated Home section was **3.46 seconds**. Both exceed the project's goals of 200 MB and two seconds. Results vary with hardware and network response time.

## Development

Run `cargo test --workspace` for the Rust tests. After UI changes, run `(cd ui && npm run build)` followed by `cargo build -p auris` and launch `./target/debug/auris` to test the embedded interface.

- [Interface guide and release measurements](ui/README.md)
- [Features that need backend support](ui/BACKEND_REQUESTS.md)
- [Architecture and design decisions](ARCHITECTURE.md)
- [Benchmark method and original baseline](BENCHMARKS.md)
- [Client research and early prototypes](RESEARCH.md)
