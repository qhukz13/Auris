// Every app command must be granted explicitly (capabilities/main.json grants them to the
// main window only). The sign-in window shows Google's pages and gets no IPC at all.
const COMMANDS: &[&str] = &[
    "get_snapshot", "sign_in", "sign_out",
    "home", "explore", "library", "browse", "lyrics", "search", "continuation",
    "play", "play_tracks", "enqueue", "player", "seek", "set_volume", "set_repeat",
    "queue_jump", "queue_remove", "queue_move",
    "rate_song", "rate_playlist", "library_toggle",
    "playlist_add", "playlist_remove", "playlist_create", "playlist_delete",
    "downloads", "download_track", "remove_download",
    "ui_ready",
];

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)))
        .expect("tauri build script");
}
