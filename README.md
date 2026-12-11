# OnRustGram (`v1.1.0`)

A clean-room, pure-Rust desktop Telegram client featuring an authentic Telegram / AyuGram Desktop Night Mode UI (`#17212B` / `#0E1621`), direct MTProto networking (`grammers-client`), ACID local message archiving (`redb 5`), Ghost Mode, Anti-Delete Media Vault, Visual Word-Diff Edit History, Multi-Account Switching, SOCKS5 Proxy, Streamer Mode, Local Passcode Encryption (`ChaCha20-Poly1305`), and Windows System Tray integration.

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

## Features

### Authentic Telegram & AyuGram Desktop Interface (`eframe` / `egui 0.38`)
- **Two-Column + Collapsible Chat Info Layout**: Sleek borderless AyuGram-style custom titlebar with edge resize, left sidebar with hamburger menu, rounded search pill (`Ctrl+K` / `Ctrl+F`) with live global `@username` & public channel resolution (`contacts.resolveUsername` + `contacts.search`), built-in + server-synced custom folder tabs (`messages.getDialogFilters`), clean flat chat rows (real circular avatars, unread pills, red `Draft:` indicators, double-checkmarks, pinned badges), deep navy chat canvas with date dividers, and a collapsible right-side **Chat Info & Shared Media Panel** (`Photos` / `Files` / `Links` / `Deleted` / `Members`).
- **Forum Supergroup Topics**: Displays live Forum Topic filter chips (`messages.getForumTopics`) below the chat header.
- **Navigation Drawer & Settings**: Multi-account switcher (`+ Add Account` with isolated sessions & `redb` archives), `OnRustGram Settings`, live editable `My Profile` (`users.getFullUser` / `account.updateProfile` / `account.updateUsername` + scannable `t.me/<username>` QR modal), `New Group`, `New Channel`, `Contacts`, `Calls`, `Saved Messages`, `Mark All Read on Server`, dedicated `English / Русский` localization, jitter-free `85%–150%` interface scaling, and live **Night Mode**, **Ghost Mode**, **Streamer Mode** (`Ctrl+Shift+S`), and **Lock App** (`Ctrl+L`) controls.
- **Real Archive Folder (`folder_id = 1`)**: Dedicated `Archive` row at the top of the sidebar showing comma-separated archived group/channel titles, in-place Archived Chats view, and live `folders.editPeerFolders` archive/unarchive sync.

### Media, Previews & Messaging (`v0.5.0` → `v1.1.0`)
- **Auto-Download Media Cache & Anti-Recall Vault**: Background 4-way concurrent downloader caches incoming photos, stickers, voice/audio notes, and small text/code files into `cache/media/` right on arrival — providing instant previews and preserving media even if the sender deletes it seconds later.
- **In-App Fullscreen Image Lightbox & Media Albums**: Click any photo for zoomed viewing (`-` / `100%` / `+` / scroll wheel), `←`/`→` gallery navigation, **Copy Image**, **Save As...**, and 2-column photo mosaic grids for `grouped_id` albums.
- **Inline Text & Source-Code Previews**: `.txt`, `.md`, `.json`, `.toml`, `.rs`, `.py`, `.log`, `.csv`, etc. render a 12-line monospace preview card inline plus a full-file reader modal with line numbers and **Copy All**.
- **Rich Text Entities & Outgoing Markdown**: Renders `Bold`, `Italic`, `Underline`, `Strike`, `Code`, fenced `Pre` code blocks with one-click **Copy Code**, click-to-reveal `Spoiler`, clickable URLs/mentions/hashtags, WebPage Link Preview cards, Emoji Reactions (`messages.sendReaction`), and interactive Polls (`messages.sendVote`).
- **Attachments, Clipboard Paste & Live Progress Bars**: Native Windows file picker (`rfd`), drag-and-drop queueing, `Ctrl+V` clipboard screenshot paste, and real-time streaming upload/download progress bars (`upload_stream` / `iter_download`).
- **Forwarding, Pagination & Jump-to-Reply**: Normal Forward, **No-Quote / Anonymous Forward** (`drop_author`), Multi-Select action bar, infinite scroll-up history pagination, click-to-jump on quoted replies & Pinned Message Banner with highlight flash, per-chat saved Drafts, and live incoming Typing Indicators.

### AyuGram Privacy & Security Suite
- **Ghost Mode + Per-Chat Overrides + Mark Read After I Reply**: Suppress read receipts, typing status, and stay offline globally, whitelist individual chats from the header, or automatically mark a chat read when *you* reply.
- **Anti-Delete & Visual Word-Diff Edit History + Global Forensic Feed**: Remotely deleted messages stay preserved locally (`[DELETED]`), edits display green-insertion / crimson-strikethrough word diffs (`v1 → v2 → current`), and the **Deleted & Edited Feed** aggregates every archived event across all chats with jump links and JSON export.
- **Local Regex Ad / Spam Hider**: Collapse channel promo/ad posts locally using customizable regex rules without leaving the channel.
- **Local Passcode Lock & ChaCha20-Poly1305 Encryption**: Lock OnRustGram (`Ctrl+L` or on startup) and encrypt MTProto session keys on disk at rest with iterated SHA-256 KDF + `ChaCha20-Poly1305`.
- **SOCKS5 Proxy & Windows Integration**: Built-in SOCKS5 proxy support (`grammers-mtsender/proxy`) accessible right from the Login Modal and Settings, custom embedded Windows `.ico` (`winres`), Windows System Tray (`tray-icon`) with minimize-to-tray, and native Windows desktop notifications (`notify-rust`).

## Build & Run

```powershell
# Optional: bake your own my.telegram.org API credentials into release builds
$env:ONRUSTGRAM_API_ID = "YOUR_API_ID"
$env:ONRUSTGRAM_API_HASH = "YOUR_API_HASH"

cargo test
cargo build --release
.\target\release\OnRustGram.exe
```

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)**. See [LICENSE](LICENSE) for full details.
