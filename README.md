# OnRustGram

A clean-room, pure-Rust desktop Telegram client featuring an authentic Telegram / AyuGram Desktop Night Mode UI (`#17212B` / `#0E1621`), direct MTProto networking (`grammers-client`), ACID local message archiving (`redb`), Ghost Mode, Anti-Delete, Edit History, QR Code Login, real Archive Folder, and native file/photo attachments.

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

## Features

- **Authentic Telegram Desktop Interface (`eframe` / `egui`)**:
  - Classic two-column layout: left sidebar with hamburger menu, rounded search pill (`Ctrl+K` / `Ctrl+F`), optional folder filter tabs (`All`, `Unread`, `Direct`, `Groups`, `Channels`), and clean flat chat rows (avatars, unread pills, double-checkmarks, pinned indicators) + deep navy chat canvas.
  - Slide-out navigation drawer with account switcher, `OnRustGram Settings`, `My Profile` (with scannable `t.me/<username>` QR modal), `New Group`, `New Channel`, `Contacts` (with sorting & `Add Contact`), `Calls`, `Saved Messages`, `Mark All Read on Server`, and live **Night Mode** & **Ghost Mode** switches.
  - Full functional Settings modal with live search, `Notifications`, `Chat Settings` (`HH:MM:SS` toggle, compact mode, auto-download), `Chat Folders`, `OnRustGram Settings`, `English / Русский` language switcher, and interface scale slider.
- **Real Archive Folder (`folder_id = 1`)**:
  - Dedicated `Archive` row at the top of the sidebar displaying comma-separated archived group/channel titles and total unread count.
  - Clicking `Archive` switches the sidebar in-place into the **Archived Chats** view (`←` back arrow with blue main-unread pill badge + archived groups/channels list).
  - Archive or unarchive any chat via right-click context menu or chat header button (synced via `folders.editPeerFolders`).
- **Working Telegram Login (QR Code & Phone)**:
  - **QR Code Login (`auth.exportLoginToken` + `UpdateLoginToken`)**: renders a scannable QR code (`tg://login?token=...`) that holds steady until scanned or expired, wakes up instantaneously via Telegram's `UpdateLoginToken` push update, handles automatic DC migration (`auth.importLoginToken`), and supports 2FA Cloud Passwords.
  - **Clean Phone Login**: enter phone number → code → 2FA password without mandatory API ID/Hash friction (uses open-source Telegram Desktop defaults with optional compile-time `ONRUSTGRAM_API_ID`/`ONRUSTGRAM_API_HASH` or runtime `API Settings` override).
- **Real File & Photo Attachments + Inline Previews**:
  - Native Windows file picker (`rfd`) via the Paperclip button **and** Drag & Drop files directly onto any chat window.
  - Pending attachments preview strip with image thumbnails, file sizes, `Photo`/`File` send mode toggle, and caption support.
  - Uploads directly via MTProto (`client.upload_file` + `InputMessage::photo`/`file`), renders decoded photos inline inside bubbles (`image`), displays clickable Telegram document cards, and supports on-demand Telegram media downloads (`download_media`).
- **Full Group Chat Actions & Emoji Picker**:
  - Pinned message banner, member/subscriber counts, 34px incoming group avatars, colored sender names, left-bar quoted replies, inline Emoji Picker, and right-click message actions (**Reply**, **Copy**, **Edit**, **Pin**, **Delete**, **Download/Open**, **Edit History**).
- **Ghost Mode Privacy Suite & Anti-Delete (`redb 5`)**:
  - Suppress read receipts, typing indicators, and keep status offline.
  - Remotely deleted messages stay preserved locally with crimson `[DELETED]` badges, and every edit revision is stored in an expandable timeline with JSON chat export.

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
