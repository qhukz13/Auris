# Auris Refined · backend follow-ups

The UI uses the existing TypeScript IPC surface. These requests describe capabilities for a later contract revision. They are not commands implemented by this branch.

| Feature | Screen | Current handling | Data or command needed |
| --- | --- | --- | --- |
| Home collections | Home | Uses library playlists, history and liked tracks. Shows one section from Home, preferring playable content. Filters out known system playlist IDs. Generic sections can include other content. | Stable semantic section roles for Listen Again and personal recommendations, owner/system flags, item counts and ordered recent likes. Prefer a single bounded Home summary request. |
| Latest additions | Library | Shows a preview of saved playlists, albums, artists and songs with links to their collections. | Cross-kind recently added feed or stable saved-at timestamps. |
| Full collection operations | Library, playlists, album, artist | Local search and sorting apply to fetched entries. Play all uses the supplied context where available. Shuffle, enqueue and playlist additions operate on loaded tracks. | Query/sort parameters, server-side shuffle and collection enqueue/add commands with paging and eligibility metadata. |
| Search suggestions and ranking | Search, Ctrl+K | Top bar previews up to five real results from debounced search. Quick Search matches recent queries, destinations and queue titles. Uses provider sections and filters. | Suggestions and typed target IDs, optional top-result marker and canonical category IDs. |
| Playlist editing | Playlist detail | Create private playlists, add and remove using real item IDs, delete where marked editable. | Update title, artwork, privacy or description, reorder entries, and expose write permissions on summary items. |
| Save state | Album, artist, playlist | Use library toggle tokens and like status on items when supplied. Headers lack save state. | Header kind, editable/save capabilities, subscription status, library feedback tokens or subscription commands. Structured artist release types and years for dedicated filters. |
| Bulk changes | Liked Songs | Batch enqueue and confirmed sequential unlikes use the existing commands. | Atomic or per-item batch rating response with retryable failures. |
| Clear upcoming | Queue | The only clear command stops playback and clears all tracks. The UI confirms exactly that. | Clear upcoming only, retaining the current track and position. Stable occurrence IDs and expected version for edits. |
| Lyrics | Full player, queue, mini player | Artwork and minimal views only. | Resolve the provider lyrics tab from the next response by video ID. Return availability, plain or timestamped lyrics, attribution, language, errors. |
| Waveform | Now Playing, mini player | Seek position only. | Optional bounded cached amplitude envelope keyed by track. No continuous audio analysis in JavaScript. |
| Mini Player | Player bar | Omitted. | Native window lifecycle, shared playback snapshot and events, sizing, restore main window, authorized always-on-top support. |
| Accounts | Account, preferences | Uses actual provider sign-in and status events. Displays Premium only on positive evidence. Preferences, shortcuts and pins are device-local. | Stable opaque account ID for separate preferences, account list and switch operation, authentication failure, retry and reconnect events, optional entitlement state. |
| Shortcut artwork | Shortcut editor | Uses source thumbnails, local glyphs and accent colors. | Restricted artwork picker/import, resized cache asset and deletion, stable account-scoped source identifiers. |
| General and system controls | Settings | Local presentation and keybindings only. Existing close-to-tray, session restore and media key handling remain owned by the host. | Read/write startup, tray, restore and system-media preferences, supported locales and desktop availability. |
| Audio policy | Playback | Existing seek, volume, repeat, shuffle, queue and stream details. | Quality options and entitlement limits, volume/queue restore preferences, end-of-queue policy and radio-continuation preferences. |
| Resources and configuration | Performance, Advanced | CSS motion and local theme/preferences reset. Theme JSON via text field only. | Cache/quality budgets and purge, low-resource policy, on-demand metrics, validated app configuration transfer, open config location, redacted diagnostics and reset commands. |
| Build metadata | About | Shows app identity and font attribution. | Version, build target, revision, full licenses, credits, approved repository URL and safe open operation. |

The detail views intentionally accept localized header text, section names and provider filters. Do not infer edits, entitlement, or content ownership from those strings. No endpoint above requires exposing raw session data to the WebView.
