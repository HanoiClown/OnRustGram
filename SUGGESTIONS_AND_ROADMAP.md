# OnRustGram — Suggestions, Missing Features Audit & Roadmap

**Project:** `OnRustGram` (`C:\Users\tima1\.gemini\antigravity\scratch\OnRustGram`)  
**Repository:** https://github.com/HanoiClown/OnRustGram  
**Current Version:** `v1.0.0` (GNU GPLv3)  
**Last Updated:** 2026-12-11

---

## 1. Summary of Recent Updates & Changes (`v0.1.0` → `v0.4.0`)

### `v0.1.0` → `v0.2.0` (Core Engine & Desktop UI Redesign)
- Rebranded project to **OnRustGram** and switched license to **GNU GPLv3** (`LICENSE`).
- Built pure-Rust MTProto client (`grammers-client 0.12`) + ACID local database (`redb 5`) + Night Mode UI (`eframe`/`egui 0.38`, `#17212B` / `#0E1621`).
- Implemented **Ghost Mode** (suppress read receipts, typing indicators, online status), **Anti-Delete** (preserve remotely deleted messages locally), and **Edit History** (record every text revision).
- Added slide-out Navigation Drawer, Settings, My Profile, Contacts, and Calls modals, plus live **English / Русский** localization.

### `v0.3.0` (Real Archive Folder, QR/Phone Login UI & Group Bubbles)
- Converted `Archive` from a settings shortcut into a **real Telegram Archive Folder (`folder_id = 1`)** with comma-separated archived chat preview, in-sidebar archived chat list (`←` back arrow + blue unread badge), and live `folders.editPeerFolders` archive/unarchive sync.
- Added **Pinned Message Banner**, group member/subscriber counts, 34px incoming sender avatars, colored sender names, and left-bar quoted reply boxes.
- Fixed `FileSession::has_saved_auth` so cancelled login attempts do not trigger false session restores on startup.

### `v0.4.0` (Working Live QR Login, File Upload Picker & Modal Wiring)
- **Fixed QR Login**: Replaced rate-limited test API ID (`17349` → `API_ID_PUBLISHED_FLOOD`) with open-source Telegram Desktop client defaults (`2040` + custom override support) and rewrote the QR loop around `Update::LoginToken` server push events + automatic DC migration (`auth.importLoginToken`).
- **Added Native File Picker & Outgoing Previews**: Integrated `rfd` native Windows file dialog on the Paperclip button, drag-and-drop file queueing, pending attachment preview chips, `client.upload_file` MTProto uploads, inline image decoding (`image`) for locally attached photos, and clickable document cards.
- **Added Chat & Modal Actions**: Added right-click Edit / Pin / Delete message actions, inline Emoji Picker, Create Group, Create Channel, Add Contact, Profile QR modal, and Settings sub-pages.

---

## 2. Why Image Previews, Text Files & Media Still Fall Short Today (Root-Cause Audit)

Even after `v0.4.0`, several critical gaps remain when using a **live Telegram account**:

1. **Incoming Telegram Photos Are Not Auto-Downloaded (`attachment_path` is `None`)**
   - When `LoadMessages` or `Update::NewMessage` receives a photo from Telegram, `message_to_stored()` sets `has_remote_media = true` and `attachment_is_image = true`, **but does not automatically download the photo bytes to disk**.
   - Result: only *photos you just uploaded from your own PC* show an inline image preview immediately. Incoming/historical Telegram photos appear as a generic download card (`photo_123.jpg · Click to download`) until manually clicked, even when `Auto-download photo previews` is enabled in Settings.
2. **No Inline Preview for Text, Code, Config, or Log Files (`.txt`, `.md`, `.json`, `.rs`, `.py`, `.log`, `.csv`)**
   - Text files and source code attachments only display a `[Document]` filename/size badge and launch external Windows Explorer when clicked.
   - Users cannot read `.txt` / `.json` / `.rs` / `.log` snippets inline inside the bubble, view them inside an in-app text viewer, or copy their contents with one click.
3. **No In-App Image Lightbox / Full-Resolution Viewer**
   - Clicking an inline photo shells out to `explorer.exe` instead of opening a fast Telegram-style dark fullscreen overlay with zoom, pan, `←`/`→` gallery stepping, `Copy Image`, and `Save As...`.
4. **No `Ctrl+V` Clipboard Screenshot / Image Paste**
   - Pressing `Win+Shift+S` and `Ctrl+V` inside a chat does not paste clipboard images yet — users are forced to save screenshots to a file first.
5. **No Real User / Group / Channel Avatar Images**
   - Sidebar rows, Contacts, Profile, and group sender bubbles still draw colored initials circles instead of downloading real Telegram profile photos (`client.download_profile_photo`).
6. **No Upload / Download Progress Indicators**
   - Large files show a static `"Uploading..."` / `"Downloading..."` toast instead of a live byte/percentage progress bar on the message bubble.
7. **Sandbox Demo Chats Remain Mixed in `redb` After Logging In**
   - Seeded demo chats (`Alex Mercer`, `Rust Core Engineers`, etc.) are stored in the same `chats` table and are not automatically purged when a real Telegram session signs in.

---

## 3. Feature & Improvement Suggestions

### Priority 1 — Image Previews, Text File Previews & Media Pipeline (High Impact)

| # | Feature | Details & Technical Approach |
|---|---|---|
| **1.1** | **Automatic Background Photo & Thumbnail Downloader** | Add an async media worker queue in `telegram.rs`. Whenever `LoadMessages` or `Update::NewMessage` sees `Media::Photo` (or image `Media::Document` under e.g. 10 MB when `auto_download_photos` is ON), automatically download into `data_dir/cache/media/<chat_id>_<msg_id>.jpg`, update `redb`, and repaint so every photo in chat renders inline automatically. |
| **1.2** | **Instant Blur / Micro-Thumbnail Placeholders** | Extract MTProto `PhotoSize::Stripped` / `PhotoCachedSize` inline bytes directly from the message payload so blurred preview dimensions appear in `0 ms` before the full image finishes downloading (zero layout jump). |
| **1.3** | **Inline Text & Source-Code File Preview Card** | For `.txt`, `.md`, `.log`, `.json`, `.toml`, `.yaml`, `.csv`, `.rs`, `.py`, `.js`, `.ts`, `.c`, `.cpp`, `.html`, `.css` files (up to e.g. 256 KB auto-fetched): render a monospace preview box directly inside the bubble showing the first 12–15 lines, line count, file size, a **Copy Text** button, and an **Expand Full File** modal viewer with syntax highlighting (`syntect`). |
| **1.4** | **In-App Image Lightbox & Media Gallery** | Clicking any inline photo opens an in-app dark overlay (`Order::Foreground`) supporting mouse-wheel zoom, drag-to-pan, `←`/`→` previous/next image in chat, `Ctrl+C` copy image to clipboard, and `Save As...` via `rfd::FileDialog::save_file()`. |
| **1.5** | **`Ctrl+V` Clipboard Image & File Paste** | Use `arboard::Clipboard` (already compiled in dependency tree) to detect `Ctrl+V` image bitmaps and file lists from Windows Explorer, encode pasted screenshots to temp PNGs in `data_dir/cache/clipboard/`, and pop them straight into the pending attachment bar with thumbnail preview. |
| **1.6** | **Real Telegram Profile & Chat Avatars** | Background-fetch peer avatars via `client.download_profile_photo(peer, ...)` into `data_dir/cache/avatars/<peer_id>.jpg` and render circular textured avatars in the sidebar, chat header, group bubbles,drawer, and Contacts. |
| **1.7** | **Media Albums (`grouped_id` Mosaic Grid)** | Group consecutive messages sharing MTProto `grouped_id` into a compact 2×2 / 3×2 Telegram photo grid bubble instead of separate vertical bubbles. |
| **1.8** | **Stickers, Animated GIFs, Voice Notes & Link Cards** | Render `.webp` static stickers borderlessly; decode animated GIFs/WebP frame-by-frame; render `Media::WebPage` rich link preview cards (site name, title, description, thumbnail); add Opus voice note playback (`rodio` / `symphonia`) with waveform bars; show PDF first-page / video frame thumbnails. |
| **1.9** | **Live Upload & Download Progress Bars** | Stream uploads/downloads chunk-by-chunk (`download_iter` / custom `AsyncRead` progress wrapper) and emit `BackendEvent::TransferProgress { chat_id, msg_id, transferred, total }` with a cancel `×` button. |

---

### Priority 2 — Core Telegram Desktop Parity

| # | Feature | Details & Technical Approach |
|---|---|---|
| **2.1** | **Rich Text Formatting & Clickable Links/Mentions** | Parse Telegram `MessageEntity` (`Bold`, `Italic`, `Underline`, `Strike`, `Code`, `Pre` code blocks with Copy Code button, `Spoiler` click-to-reveal, `TextUrl`, `Url`, `Mention`, `Hashtag`) into styled `egui::text::LayoutJob` spans, and parse outgoing Markdown (`` `code` ``, `**bold**`, `||spoiler||`). |
| **2.2** | **Infinite History Pagination (Scroll-Up Loading)** | Detect when `ScrollArea` reaches the top of loaded history and request `iter_messages(peer).offset_id(oldest_msg_id).limit(50)` so users can browse years of history seamlessly. |
| **2.3** | **Click-to-Jump on Replies & Pinned Messages** | Clicking a quoted reply box or the Pinned Message Banner smoothly scrolls to `msg_id` (fetching older history if needed) and briefly highlights the target bubble. |
| **2.4** | **Forward Messages & Multi-Select Action Bar** | Right-click → `Forward` / `Select`: choose multiple messages to forward, copy, export, or bulk-delete via a top action bar, with a target chat picker modal. |
| **2.5** | **Emoji Reactions & Interactive Polls** | Render reaction count pills (`👍 4`, `❤️ 2`, `🔥 1`) beneath message bubbles, allow clicking to toggle `messages.sendReaction`, and render `Media::Poll` choices with vote percentages. |
| **2.6** | **Right-Side Chat Info & Shared Media Panel** | Clicking the chat header opens a collapsible right panel showing bio/username/invite link, group member list (with admin badges & online count), and tabs for **Photos**, **Files**, **Links**, and **Deleted Messages**. |
| **2.7** | **True Multi-Account Switching** | Store per-account sessions (`sessions/account_<uid>.json`) and namespaces in `redb` so `+ Add Account` in the drawer lets you stay logged into 2–5 Telegram accounts simultaneously with instant 1-click switching and combined unread badges. |
| **2.8** | **Server-Synced Custom Chat Folders & Forum Topics** | Sync real user folders via `messages.getDialogFilters` and support supergroup **Forum Topics** (`channels.getForumTopics`) as a sub-sidebar or topic chips. |
| **2.9** | **Per-Chat Drafts & Live Typing Indicators** | Auto-save unsent text per chat in `redb` (showing red `Draft:` preview in the sidebar like Telegram Desktop) and display incoming `"Elena is typing..."` / `"sending file..."` status in the chat header. |

---

### Priority 3 — Signature AyuGram Power Features

| # | Feature | Details & Technical Approach |
|---|---|---|
| **3.1** | **Anti-Recall Media Vault (Pre-Cache Before Deletion)** | Eagerly cache incoming photos, stickers, voice messages, round videos, and small documents **the instant `Update::NewMessage` arrives**. If the sender deletes the photo 2 seconds later, OnRustGram preserves *both* the text and the actual image/media file locally! |
| **3.2** | **"Send Read Receipt After I Reply" & Per-Chat Ghost Rules** | Add AyuGram's best workflow: keep Ghost Mode (`dont_read_messages`) active while reading, then automatically mark the chat as read on the server the moment *you* send a reply — plus per-chat Ghost Mode whitelist/overrides. |
| **3.3** | **Visual Word-Diff for Edited Messages** | Upgrade the `edited (N) ▾` panel to highlight exact word insertions (green) and removals (strikethrough red) between `v1 → v2 → current`, plus track caption & media replacements. |
| **3.4** | **No-Quote / Anonymous Forwarding ("Forward without author")** | Re-send text & downloaded media cleanly to another chat without the `"Forwarded from ..."` header, matching AyuGram's clean forward option. |
| **3.5** | **Global Deleted & Edited Forensic Feed** | A dedicated view in `OnRustGram Settings` listing *every* deleted and edited message across *all* chats chronologically with chat jump links and search. |
| **3.6** | **Streamer Mode & Local Passcode Lock + DB Encryption** | 1-click **Streamer Mode** toggle (blurs phone numbers, usernames, avatars, and unselected chat previews) + local 4-digit/password app lock encrypting `telegram_session.json` and `redb` at rest with `chacha20poly1305` + OS keyring. |
| **3.7** | **Local Message Filters (Regex Ad / Spam Hider)** | AyuGram-style regex/keyword filter rules to collapse or auto-hide repetitive promo/ad posts in channels without leaving the channel. |

---

### Priority 4 — Desktop Integration, Reliability & Polish

| # | Feature | Details & Technical Approach |
|---|---|---|
| **4.1** | **Auto-Purge Demo Sandbox Chats on First Real Login** | As soon as `finish_authorization` succeeds, delete demo peer IDs (`900_*`, `-900_*`, `-910_*`) from `redb` so only real Telegram chats and real archived chats remain. |
| **4.2** | **Windows System Tray, Taskbar Unread Badge & Native Toasts** | Minimize-to-tray option (`tray-icon`), Windows toast notifications (`notify-rust`) with click-to-open-chat, and taskbar unread counter overlay. |
| **4.3** | **SOCKS5 / MTProxy Configuration** | Enable `grammers-mtsender/proxy` and add a **Proxy Settings** dialog directly on the Login modal and in Settings so users behind firewalls can connect via SOCKS5. |
| **4.4** | **Virtualized Timeline Rendering for 50k+ Message Chats** | Cache per-message heights and cull off-screen bubbles so massive supergroups stay locked at 60–144 FPS and <40 MB RAM. |
| **4.5** | **Custom Theme Editor & `.exe` Windows Icon / Installer** | Embed a crisp custom `.ico` via `winres` in `build.rs`, add accent color / chat wallpaper customization, and add a GitHub Actions workflow producing prebuilt `OnRustGram-win64.exe` releases. |

---

## 4. Recommended Next Phases

- **Phase A (`v0.5.0` — Complete Media & Preview Overhaul)** — ✅ **COMPLETED & SHIPPED**:
  1. ✅ Auto-purge demo sandbox chats on real login (**4.1**)
  2. ✅ Automatic background photo, sticker, & small text/code downloader + disk cache (`cache/media/`) (**1.1**)
  3. ✅ Inline `.txt` / `.md` / `.json` / `.rs` / `.py` / `.log` / `.csv` monospace preview card + in-app full-file scrollable viewer modal with line numbers & Copy All (**1.3**)
  4. ✅ In-app fullscreen Image Lightbox viewer (zoom, `←`/`→` gallery navigation, Copy Image, Save As...) + `Ctrl+V` clipboard screenshot paste (**1.4**, **1.5**)
  5. ✅ Real Telegram user/group/channel circular profile photo avatars (`cache/avatars/`) (**1.6**)
- **Phase B (`v0.6.0` — AyuGram Vault & Core Chat UX)** — ✅ **COMPLETED & SHIPPED**:
  1. ✅ Anti-Recall Media Vault pre-caching incoming photos, stickers, voice/audio & small docs before deletion (**3.1**)
  2. ✅ "Mark Read After I Reply" + per-chat Ghost Mode overrides (**3.2**) & visual word-diff edit history (`v1 → v2 → current`) (**3.3**)
  3. ✅ Rich text entities (`Bold`, `Italic`, `Code`, fenced `Pre` + Copy Code, click-to-reveal `Spoiler`, clickable URLs/mentions/hashtags) & outgoing Markdown parser (**2.1**)
  4. ✅ Infinite scroll-up history pagination (**2.2**), click-to-jump on quoted replies & Pinned Message Banner with highlight flash (**2.3**), Emoji Reactions & Interactive Polls (**2.5**), WebPage Link Preview cards & Media Album mosaic grid (**1.7**, **1.8**)
  5. ✅ Forward Messages, No-Quote / Anonymous Forward (`drop_author`), Multi-Select action bar (**2.4**, **3.4**), per-chat saved Drafts & live Typing Indicators (**2.9**), and Global Deleted & Edited Forensic Feed (**3.5**)
- **Phase C (`v1.0.0` — Multi-Account, Chat Info, Tray, Proxy & Privacy)** — ✅ **COMPLETED & SHIPPED**:
  1. ✅ Collapsible right-side Chat Info & Shared Media Panel (`Photos`, `Files`, `Links`, `Deleted`, `Members` + live `GetFullUser`/`GetFullChannel`/`GetParticipants`) (**2.6**)
  2. ✅ True Multi-Account Switcher with isolated per-account sessions & `redb` archives in Navigation Drawer (**2.7**)
  3. ✅ Server-synced Custom Chat Folders (`messages.getDialogFilters`) & Forum Supergroup Topics (`messages.getForumTopics`) (**2.8**)
  4. ✅ SOCKS5 Proxy Settings (`grammers-mtsender/proxy`) in both Login Modal and Settings (**4.3**)
  5. ✅ Streamer Mode (`Ctrl+Shift+S`) & Local Passcode Lock with `ChaCha20-Poly1305` on-disk session encryption (`Ctrl+L`) (**3.6**)
  6. ✅ Local Regex Ad / Spam Hider with editable rules & collapsible reveal pills (**3.7**)
  7. ✅ Windows System Tray (`tray-icon` + minimize-to-tray), native desktop notifications (`notify-rust`), live streaming upload/download progress bars (**1.9**, **4.2**), and custom embedded `.ico` via `winres` (**4.5**)
