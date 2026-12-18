#!/bin/sh
# Install an extracted Auris Linux release for the current desktop user.
set -eu
cd "$(dirname "$0")"
if pgrep -x auris >/dev/null 2>&1; then
  echo 'Choose Quit in the Auris tray menu before updating.' >&2
  exit 1
fi
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin/auris"
icon="$data/icons/hicolor/256x256/apps/dev.auris.app.png"
entry="$data/applications/dev.auris.app.desktop"
install -Dm755 auris "$bin"
install -Dm644 icon.png "$icon"
mkdir -p "$data/applications" "$data/licenses/auris"
install -m644 licenses/* "$data/licenses/auris/"
cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Auris
GenericName=Music Player
Comment=Listen to YouTube Music and saved tracks
Exec="$bin"
TryExec=$bin
Icon=$icon
Terminal=false
Categories=AudioVideo;Audio;Music;Player;
Keywords=YouTube;Music;Streaming;Playlists;Offline;
DESKTOP
if command -v update-desktop-database >/dev/null; then update-desktop-database "$data/applications"; fi
echo "Installed $bin"
