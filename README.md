# OnRustGram

A pure-Rust desktop Telegram client featuring an authentic Telegram / AyuGram Desktop dark UI (`#17212B` / `#0E1621`), pure-Rust MTProto networking (`grammers`), ACID local message archiving (`redb`), Ghost Mode, Anti-Delete, and Edit History.

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

## Features

- **Authentic Telegram Desktop Interface (`eframe` / `egui`)**:
  - Classic two-column layout: left sidebar with hamburger menu, rounded search pill, and clean flat chat list (avatars, unread pills, double-checkmarks, pinned indicators) + deep navy chat canvas.
  - Slide-out navigation drawer with account switcher, `OnRustGram Settings`, `My Profile`, `Contacts`, `Calls`, `Saved Messages`, `Mark All Read on Server`, and live **Night Mode** & **Ghost Mode** toggle switches.
  - Full centered modals with dimmed backdrop: **Settings** (with `OnRustGram Settings` sub-menu, live `English / Русский` language switcher, and interface scale slider), **My Profile**, **Contacts**, and **Calls**.
- **Pure-Rust Telegram MTProto (`grammers-client 0.12`)**:
  - Direct connection to Telegram datacenters (API ID & API Hash from https://my.telegram.org, phone number, login code, 2FA cloud password, persistent local session).
- **Ghost Mode Privacy Suite**:
  - Suppress read receipts (`messages.readHistory` / `channels.readHistory`), typing broadcasts, and keep account status offline.
- **Anti-Delete & Edit History (`redb 5`)**:
  - Remotely deleted messages stay preserved locally with red `[DELETED]` timestamp badges.
  - Every previous version of an edited message is archived with an expandable timeline inside the message bubble.
  - Export any chat (including deleted messages & edit history) to JSON.

## Build & Run

```powershell
cargo test
cargo build --release
.\target\release\OnRustGram.exe
```

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)**. See [LICENSE](LICENSE) for full details.
