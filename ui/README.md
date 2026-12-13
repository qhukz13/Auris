# Auris Refined for Linux

Auris uses framework-free TypeScript and CSS in Tauri 2 with WebKitGTK. The Rust host handles sign-in, library requests, playback, media keys and the tray. Inter is [bundled locally](src/fonts/LICENSE.md).

## Using the desktop client

- **Home** opens with My Playlists, Listen Again, Recently Liked and one recommendation block. Use the playlist arrows to browse covers. Pin a playlist from its menu to bring it to the front. Settings → Layout controls section order, visibility, item counts and presentation.
- **Search** previews up to five real results after a 350 ms typing pause. Use the arrow keys to select a result, Enter to open it and Escape to dismiss the preview. Enter in the field opens full results. Ctrl+K opens a separate local palette for navigation, recent searches and queued music.
- **Tracks** have Play next and Add to queue buttons before the duration. Right-click for additional actions. Local filtering and sorting cover loaded entries. Some collection actions also apply only to loaded tracks.
- **Up next** scrolls through 30 upcoming tracks per page in the sidebar and 60 in the expanded queue. Use Next tracks for the next page. Drag to reorder. Clearing the entire queue also stops playback.
- **Personalization** includes editable shortcuts, resizable panels, keybindings and four theme presets. Preferences and pins are local to the desktop profile and shared across accounts. Theme JSON can be copied into or out of the editor.

A detached Mini Player and several account and playback options require host support. See [backend requests](BACKEND_REQUESTS.md) for the exact gaps and current behavior.

## Now Playing lyrics

Synced is the default view. Change it in **Settings → Appearance → Default view** or use the in-player selector for the current visit. Lyrics focus gives the text more room. Minimal hides the lyrics. Appearance also offers larger text and an enhanced effects switch. Turn effects off to remove blur and smooth scrolling.

Click the player artwork to load YouTube Music lyrics for the current song. The title appears below the cover. Timed lines follow playback and support click-to-seek. Scroll to read ahead and choose **Return to live line** to follow playback again. If YouTube Music has no usable timing, Auris queries LRCLIB with the current title and first artist. It checks duration locally within two seconds. No session credentials go to LRCLIB. If neither source has timing, choose **Auto-scroll** for estimated progress through the text or **Open LRC** for precise cues. Estimated progress spaces lines evenly and can drift from vocals.

**Open LRC** attaches a timed file (up to 128 KiB) to the current video in local WebView storage. This override persists across accounts on the same desktop profile. **Use original** removes it. No lyric files are uploaded.

### Default keys

| Keys | Action |
| --- | --- |
| Ctrl+F or / | Focus local search when available, otherwise the top search bar |
| Ctrl+K | Quick Search |
| Ctrl+, | Settings |
| Alt+Left / Alt+Right | Back / forward |
| Space | Play or pause |
| P / N | Previous / next track |
| Left / Right | Seek backward / forward 10 seconds |
| Q | Toggle queue |

## Build and install

Use the [host prerequisites](../CODEX_HANDOFF.md#run-and-build), Rust and Node.js with npm. From the repository root, build the interface before compiling the host. The executable embeds the UI assets.

```sh
(cd ui && npm ci && npm run build)
cargo build --release -p auris
```

Choose **tray → Quit** before launching a replacement. Closing the window keeps the previous instance running. Run `./target/release/auris` directly or install for the current user. These commands replace the local Auris executable, icon and launcher at the paths shown.

```sh
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin/auris"
icon="$data/icons/hicolor/256x256/apps/dev.auris.app.png"
entry="$data/applications/dev.auris.app.desktop"
install -Dm755 target/release/auris "$bin"
install -Dm644 app/icons/icon.png "$icon"
mkdir -p "$data/applications"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Auris
GenericName=Music Player
Comment=Listen to YouTube Music
Exec="$bin"
TryExec=$bin
Icon=$icon
Terminal=false
Categories=AudioVideo;Audio;Music;Player;
Keywords=YouTube;Music;Streaming;Playlists;
EOF
desktop-file-validate "$entry"
update-desktop-database "$data/applications"
```

The last two commands use desktop-file-utils. Search for **Auris** in the application menu. After rebuilding, repeat the executable install step to update the installed copy.

## Release measurements

Signed-in runs on the [baseline machine](../BENCHMARKS.md) with the window open. Memory is process-tree PSS. Startup uses five warm and three cold runs. Playback ran for 120 seconds and navigation for 300 seconds.

| Metric | Original baseline | Refined b0c3801 | Refined 448a2c7 |
| --- | ---: | ---: | ---: |
| Warm UI ready, median | 2.30 s | 2.694 s | 3.177 s |
| Cold UI ready, median | 3.46 s | 3.178 s | 3.463 s |
| Warm idle memory | 218 MB | 214.6 MB | 222.7 MB |
| First audio | 4.50 s | 4.491 s | 5.587 s |
| Playback memory, median | 230 MB | 234.0 MB | 245.2 MB |
| Playback CPU, one core | 6.0% | 6.05% | 6.6% |
| Navigation memory, median / peak | 273 / 308 MB | 266.2 / 304.2 MB | 275.5 / 312.7 MB |
| Release executable | 13.0 MB | 13.6 MB | 13.6 MB |

Warm startup exceeds the handoff's 200 ms regression threshold. Playback memory and cold startup exceed the 200 MB and two-second goals. Network response times affect startup and first audio. Refined reports UI readiness after rendering the first data-backed Home section while the remaining sections load independently. The original measurement used the Home feed response.

To repeat the measurements, quit all Auris instances and run from the repository root.

```sh
python3 -B bench/run.py startup --runs 5
python3 -B bench/run.py playback --seconds 120
python3 -B bench/run.py navigate --seconds 300
python3 -B bench/run.py startup --cold --runs 3
```
