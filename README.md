# OnRustGram (`v1.2.1`) — Windows Edition

A clean-room, pure-Rust desktop Telegram client featuring an authentic Telegram / AyuGram Desktop Night Mode UI (`#17212B` / `#0E1621`), direct MTProto networking (`grammers-client`), ACID local message archiving (`redb 5`), Ghost Mode, Anti-Delete Media Vault, Visual Word-Diff Edit History, Multi-Account Switching, SOCKS5 Proxy, Streamer Mode, Local Passcode Encryption (`ChaCha20-Poly1305`), and System Tray integration.

Licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

## Download & Install

### Windows (10 / 11, 64-bit)
Go to **[GitHub Releases](https://github.com/HanoiClown/OnRustGram/releases/latest)**:
1. **Installer (Recommended)**: Download **`OnRustGram-Setup.exe`** and run it (English & Russian setup wizard, installs per-user without admin UAC, adds Start Menu/Desktop shortcuts, optional Start with Windows, clean uninstaller).
2. **Portable**: Download **`OnRustGram-Portable-x64.exe`** and run directly from anywhere — zero extra DLLs or runtimes required.

### Other Operating Systems (Dedicated Repositories)
- **Linux** (`.deb`, `.tar.gz`, one-line installer, Wayland & X11): **[HanoiClown/OnRustGram-Linux](https://github.com/HanoiClown/OnRustGram-Linux)**
- **macOS** (Apple Silicon & Intel `.dmg`, native traffic-light controls & Menu Bar): **[HanoiClown/OnRustGram-macOS](https://github.com/HanoiClown/OnRustGram-macOS)**

---

## What's New in `v1.2.1` (Security Hardening + Active Sessions)
- **Active Sessions (Devices) Manager**: View all devices signed into your own Telegram account (`account.getAuthorizations`), check IP/country/app/platform, and terminate suspicious sessions individually or all at once right from **Settings → Active Sessions**.
- **Always-Encrypted Sessions & Argon2id**: Local Passcode now uses memory-hard **Argon2id** + OS CSPRNG (`getrandom`) salts/nonces + `zeroize` RAM wiping, encrypts SOCKS5 proxy passwords at rest, and keeps `telegram_session.json` **encrypted with ChaCha20-Poly1305 on disk at all times** (never decrypted to disk while running).
- **Brute-Force Lockout & Auto-Lock Timer**: Progressive cooldown after wrong passcode attempts, configurable inactivity auto-lock (`1m / 5m / 15m / 30m`), and RAM message wipe on lock.
- **Anti-Spoofing & Safe Link / File Guards**: Strict URL scheme allowlist (`https://`, `http://`, `tg://` only — blocking `file://`, `ms-msdt:`, UNC shares), Unicode BiDi/RLO filename spoof stripping, and safe file-manager reveal (`explorer /select`) instead of executing downloaded `.exe`/`.bat`/`.ps1`/`.lnk`/scripts.

## Highlights from `v1.2.0`
- **Official Windows `OnRustGram-Setup.exe` Installer**: Modern Inno Setup installer (EN/RU), automatic upgrade handling, clean uninstaller, and static-CRT standalone portable `.exe`.
- **Smart Multiline Composer (`Shift+Enter` / `Enter`) + `↑` Quick Edit**: Press `Enter` to send, `Shift+Enter` to insert newlines (auto-expanding), and press `↑` in an empty box to immediately edit your last sent message.
- **Floating Jump-to-Bottom (`↓`) Button**: Appears automatically with unread count badge when scrolled up reading older chat history.
- **Full Keyboard Navigation**: `Alt+↑/↓` to switch chats, `Ctrl+1..5` to switch folder tabs, `Ctrl+K/F` search, `Ctrl+V` clipboard image paste, `Ctrl+Shift+S` Streamer Mode, `Ctrl+L` Passcode Lock, `Ctrl+W` hide to tray, `Ctrl+Q` clean exit — plus a built-in shortcuts guide in **Settings → About**.
- **Launch at System Startup**: One-click toggle in **Settings → Notifications and Sounds** (Windows Registry `HKCU\...\Run`, no UAC needed).
- **Single-Instance Tray Wake**: Double-clicking `OnRustGram.exe` while it's minimized in the Windows System Tray automatically restores and focuses the running window.

## Core Features
- **Authentic Telegram & AyuGram Desktop UI (`eframe` / `egui 0.38`)**: Sleek borderless 28px `#1F2936` custom titlebar with edge resize, global `@username` & public channel search (`contacts.resolveUsername` + `contacts.search`), live editable **My Profile** (`users.getFullUser` / `account.updateProfile` / `account.updateUsername`), real Archive folder (`folder_id = 1`), Forum Topics, collapsible right-side **Chat Info & Shared Media Panel**, dedicated `English / Русский` localization, and jitter-free `85%–150%` UI scaling.
- **Media, Previews & Messaging**: Auto-download photo/text cache & Anti-Recall Media Vault, fullscreen Image Lightbox, 2-column album mosaic grids, inline monospace `.txt`/code previews, rich text entities & outgoing Markdown, fenced code blocks with Copy Code, spoilers, WebPage previews, Emoji Reactions, interactive Polls, Forward & No-Quote Forward, Multi-Select, and streaming progress bars.
- **AyuGram Privacy & Security**: Master & per-chat Ghost Mode, Mark Read After I Reply, Anti-Delete & Visual Word-Diff Edit History, Global Forensic Feed, Local Regex Ad/Spam Hider, Local Passcode Lock + `ChaCha20-Poly1305` on-disk session encryption, SOCKS5 Proxy, Streamer Mode, and Windows System Tray + desktop notifications.

## Build from Source

```powershell
cargo test
cargo build --release
.\target\release\OnRustGram.exe

# Optional: build Windows installer locally with Inno Setup 6
iscc installer\windows\onrustgram.iss
```

## License

This project is licensed under the **GNU General Public License v3.0 (GPL-3.0-or-later)**. See [LICENSE](LICENSE) for full details.
