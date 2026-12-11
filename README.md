# AyuGram RS

A clean-room, pure-Rust desktop Telegram client built on MTProto (`grammers`), an ACID embedded archive (`redb`), and a native GPU-accelerated interface (`eframe` / `egui`).

> **Proprietary Software — All Rights Reserved.** See [LICENSE](LICENSE). Do not copy, clone, modify, or redistribute without prior written permission.

## Features

- **Pure-Rust Telegram MTProto Client**: Direct connection to Telegram datacenters via `grammers-client` (phone number + verification code + 2FA cloud password, persistent local session).
- **Ghost Mode Privacy Suite**:
  - **No Read Receipts**: Read chats without sending `messages.readHistory` / `channels.readHistory` (with an optional manual **Send Read Receipt** button).
  - **No Typing Broadcasts**: Suppresses typing/upload actions.
  - **Stay Offline**: Keeps account status reported as offline.
- **Anti-Delete Archive (`redb`)**: Remotely deleted messages (`DeleteMessages` / `DeleteChannelMessages`) remain stored locally with a `[DELETED]` badge and exact deletion timestamp.
- **Edit History**: Automatically captures and stores every previous revision of edited messages with timestamps and an expandable in-bubble diff timeline.
- **Filtering & Export**: Filter chats by Unread or Has Deleted, filter messages to Deleted Only, and export any chat (including deleted messages and full edit history) to JSON.
- **Interactive Local Sandbox**: Test Ghost Mode, Anti-Delete, and Edit History live before signing in with Telegram credentials.

## Running Locally

```powershell
cargo run --release
```

To connect your live Telegram account:
1. Obtain your `api_id` and `api_hash` at https://my.telegram.org (**API development tools**).
2. Click **Connect Telegram** in the top bar, enter your API ID, API Hash, and phone number, then complete verification (and 2FA if enabled).

## Building & Testing

```powershell
cargo test
cargo build --release
```

The release executable is output to `target/release/ayugram-rs.exe`.
