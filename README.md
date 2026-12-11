# OnRustGram

A pure-Rust desktop Telegram client featuring an authentic Telegram / AyuGram Desktop dark UI (`#17212B` / `#0E1621`), pure-Rust MTProto networking (`grammers`), ACID local message archiving (`redb`), Ghost Mode, Anti-Delete, and Edit History.

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

## Features

- **Authentic Telegram Desktop Interface (`eframe` / `egui`)**:
  - Classic two-column layout: left sidebar with hamburger menu, rounded search pill, and clean flat chat list (avatars, unread pills, double-checkmarks, pinned indicators) + deep navy chat canvas.
  - Slide-out navigation drawer with account switcher, `OnRustGram Settings`, `My Profile`, `Contacts`, `Calls`, `Saved Messages`, `Mark All Read on Server`, and live **Night Mode** & **Ghost Mode** toggle switches.
  - Full centered modals with dimmed backdrop: **Settings** (with `OnRustGram Settings` sub-menu, live `English / Русский` language switcher, and interface scale slider), **My Profile**, **Contacts**, and **Calls**.
- **Real Archive Folder (`folder_id = 1`)**:
  - Dedicated `Archive` row at the top of the sidebar displaying comma-separated archived group/channel titles and total unread count.
  - Clicking `Archive` opens the in-sidebar **Archived Chats** view (`←` back arrow with blue main-unread pill badge + archived groups/channels list).
  - Archive or unarchive any chat via right-click context menu or chat header button (synced via `folders.editPeerFolders`).
- **Usual Telegram Login (QR Code & Phone)**:
  - **QR Code Login (`auth.exportLoginToken`)**: scan directly from Telegram on your phone (`Settings > Devices > Link Desktop Device`) with automatic DC migration (`auth.importLoginToken`) and 2FA cloud password support.
  - **Clean Phone Login**: enter your phone number → code → 2FA password without mandatory API ID/Hash friction (uses open-source Telegram Desktop defaults with an optional collapsible `API Settings` override for custom `my.telegram.org` keys).
- **Group Chat Design**:
  - Pinned message banner below the header, member/subscriber counters, 34px circular incoming group sender avatars, quoted reply boxes with vertical `#5EB5F7` accent bar, inline `HH:MM:SS` timestamps + double-checks, and clean right-click message menus.
- **Ghost Mode Privacy Suite**:
  - Suppress read receipts (`messages.readHistory` / `channels.readHistory`), typing broadcasts, and keep account status offline.
- **Anti-Delete & Edit History (`redb 5`)**:
  - Remotely deleted messages stay preserved locally with red `[DELETED]` timestamp badges.
  - Every previous version of an edited message is archived with an expandable timeline inside the message bubble.
  - Export any chat (including deleted messages & edit history) to JSON.

## Build & Run

```powershell
# Optional: bake your own my.telegram.org API credentials into release builds
# (same mechanism used by tdesktop/AyuGramDesktop for zero-config QR & phone login):
$env:ONRUSTGRAM_API_ID = "YOUR_API_ID"
$env:ONRUSTGRAM_API_HASH = "YOUR_API_HASH"

cargo test
cargo build --release
.\target\release\OnRustGram.exe
```

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)**. See [LICENSE](LICENSE) for full details.
