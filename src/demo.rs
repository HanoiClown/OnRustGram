use crate::models::{
    CallLogEntry, ChatInfoData, ChatKind, ChatMemberInfo, ChatSummary, ContactEntry, EditRevision,
    ForumTopicEntry, PollData, PollOptionData, ReactionEntry, StoredMessage, WebPagePreview,
    now_unix,
};
use crate::richtext::parse_outgoing_markdown;
use crate::storage::ArchiveStore;

/// Populates a clean local sandbox inside the real `redb` ArchiveStore — including
/// main chats (`folder_id = 0`) AND archived groups/channels (`folder_id = 1`) — so
/// every Telegram Desktop view works out-of-the-box before signing in.
pub fn seed_demo_sandbox(store: &ArchiveStore) -> anyhow::Result<Vec<ChatSummary>> {
    let now = now_unix();

    let chats = vec![
        // ── Main Chat List (folder_id = 0) ──
        ChatSummary {
            peer_id: 900_001,
            access_hash: 0,
            kind: ChatKind::User,
            folder_id: 0,
            title: "Alex Mercer".into(),
            username: Some("alex_dev".into()),
            avatar_path: None,
            member_count: None,
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 2,
            last_sender_prefix: None,
            last_is_outgoing: false,
            last_message_preview: "Let's meet at 19:30 instead of 18:00.".into(),
            last_timestamp: now - 45,
            deleted_count: 1,
            edited_count: 1,
            pinned: true,
            is_forum: false,
        },
        ChatSummary {
            peer_id: -900_002,
            access_hash: 0,
            kind: ChatKind::Group,
            folder_id: 0,
            title: "Rust Core Engineers".into(),
            username: Some("rust_engineers".into()),
            avatar_path: None,
            member_count: Some(28),
            pinned_message: Some(
                "OnRustGram v1.0: Chat Info Panel, Multi-Account, Folders/Topics, Proxy, Streamer Mode & Passcode Lock live!".into(),
            ),
            pinned_message_id: Some(201),
            draft_text: None,
            unread_count: 7,
            last_sender_prefix: Some("Elena".into()),
            last_is_outgoing: false,
            last_message_preview: "Zero-GC MTProto client runs at 14 MB RAM!".into(),
            last_timestamp: now - 320,
            deleted_count: 1,
            edited_count: 1,
            pinned: true,
            is_forum: true,
        },
        ChatSummary {
            peer_id: -1_000_000_900_003,
            access_hash: 0,
            kind: ChatKind::Channel,
            folder_id: 0,
            title: "OnRustGram News".into(),
            username: Some("onrustgram_news".into()),
            avatar_path: None,
            member_count: Some(1240),
            pinned_message: Some("Licensed under GNU GPLv3 — open source pure Rust.".into()),
            pinned_message_id: Some(301),
            draft_text: None,
            unread_count: 0,
            last_sender_prefix: None,
            last_is_outgoing: true,
            last_message_preview: "Ghost Mode, Anti-Delete & File Uploads v0.4 released under GPLv3".into(),
            last_timestamp: now - 900,
            deleted_count: 0,
            edited_count: 0,
            pinned: true,
            is_forum: false,
        },
        ChatSummary {
            peer_id: 900_004,
            access_hash: 0,
            kind: ChatKind::SavedMessages,
            folder_id: 0,
            title: "Saved Messages".into(),
            username: None,
            avatar_path: None,
            member_count: None,
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 0,
            last_sender_prefix: None,
            last_is_outgoing: true,
            last_message_preview: "Scan QR code in ≡ Menu → Add Account to sign in!".into(),
            last_timestamp: now - 1800,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        ChatSummary {
            peer_id: 900_005,
            access_hash: 0,
            kind: ChatKind::User,
            folder_id: 0,
            title: "Dmitry K.".into(),
            username: Some("dmitry_k".into()),
            avatar_path: None,
            member_count: None,
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 0,
            last_sender_prefix: Some("You".into()),
            last_is_outgoing: true,
            last_message_preview: "See you tomorrow at the lab!".into(),
            last_timestamp: now - 4200,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        ChatSummary {
            peer_id: -900_006,
            access_hash: 0,
            kind: ChatKind::Group,
            folder_id: 0,
            title: "CS-2506 Study Group".into(),
            username: None,
            avatar_path: None,
            member_count: Some(34),
            pinned_message: Some(
                "All students: safety guidelines were sent to corporate Outlook email.".into(),
            ),
            pinned_message_id: Some(601),
            draft_text: None,
            unread_count: 12,
            last_sender_prefix: Some("Nurali".into()),
            last_is_outgoing: false,
            last_message_preview: "Uploaded slides for Friday's lecture".into(),
            last_timestamp: now - 7400,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        // ── Archived Chats / Groups / Channels (folder_id = 1) ──
        ChatSummary {
            peer_id: -1_000_000_910_001,
            access_hash: 0,
            kind: ChatKind::Channel,
            folder_id: 1,
            title: "Rust Weekly Digest".into(),
            username: Some("rust_weekly".into()),
            avatar_path: None,
            member_count: Some(18400),
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 14,
            last_sender_prefix: None,
            last_is_outgoing: false,
            last_message_preview: "Rust 1.100 highlights, egui 0.38, and grammers MTProto".into(),
            last_timestamp: now - 600,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        ChatSummary {
            peer_id: -910_002,
            access_hash: 0,
            kind: ChatKind::Group,
            folder_id: 1,
            title: "IT Jobs & Internships".into(),
            username: Some("it_jobs_kz".into()),
            avatar_path: None,
            member_count: Some(6420),
            pinned_message: Some("Use #rust #python #backend tags when posting openings.".into()),
            pinned_message_id: Some(802),
            draft_text: None,
            unread_count: 9,
            last_sender_prefix: Some("HR Bot".into()),
            last_is_outgoing: false,
            last_message_preview: "#vacancy #rust Systems Engineer (remote / hybrid)".into(),
            last_timestamp: now - 2100,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        ChatSummary {
            peer_id: -1_000_000_910_003,
            access_hash: 0,
            kind: ChatKind::Channel,
            folder_id: 1,
            title: "OSINT & Security Feed".into(),
            username: Some("osint_feed".into()),
            avatar_path: None,
            member_count: Some(9320),
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 4,
            last_sender_prefix: None,
            last_is_outgoing: false,
            last_message_preview: "New open-source threat intelligence tools roundup".into(),
            last_timestamp: now - 5300,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
        ChatSummary {
            peer_id: -910_004,
            access_hash: 0,
            kind: ChatKind::Group,
            folder_id: 1,
            title: "Campus Lost & Found".into(),
            username: None,
            avatar_path: None,
            member_count: Some(1150),
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 0,
            last_sender_prefix: Some("Admin".into()),
            last_is_outgoing: false,
            last_message_preview: "Found USB-C charger in room C1.2.235".into(),
            last_timestamp: now - 9600,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        },
    ];

    for c in &chats {
        store.upsert_chat(c.clone())?;
    }

    let seed_messages = vec![
        StoredMessage {
            chat_id: 900_001,
            msg_id: 101,
            sender_name: "Alex Mercer".into(),
            sender_id: Some(900_001),
            text: "Hey! Are you online? Did you see my message?".into(),
            timestamp: now - 600,
            ..Default::default()
        },
        StoredMessage {
            chat_id: 900_001,
            msg_id: 102,
            sender_name: "Alex Mercer".into(),
            sender_id: Some(900_001),
            text: "Secret staging key was: staging-demo-99 (sent by mistake!)".into(),
            timestamp: now - 420,
            is_deleted: true,
            deleted_at: Some(now - 390),
            ..Default::default()
        },
        StoredMessage {
            chat_id: 900_001,
            msg_id: 103,
            sender_name: "You".into(),
            sender_id: Some(1),
            text: "Ghost Mode is ON — reading without sending read receipts.".into(),
            timestamp: now - 240,
            is_outgoing: true,
            reply_to_msg_id: Some(101),
            ..Default::default()
        },
        StoredMessage {
            chat_id: 900_001,
            msg_id: 104,
            sender_name: "Alex Mercer".into(),
            sender_id: Some(900_001),
            text: "Let's meet at 19:30 instead of 18:00.".into(),
            timestamp: now - 120,
            edit_history: vec![
                EditRevision {
                    previous_text: "Let's meet at 17:00 sharp.".into(),
                    edited_at: now - 105,
                },
                EditRevision {
                    previous_text: "Actually let's meet at 18:00.".into(),
                    edited_at: now - 80,
                },
            ],
            ..Default::default()
        },
        StoredMessage {
            chat_id: -900_002,
            msg_id: 201,
            sender_name: "Elena K.".into(),
            sender_id: Some(77),
            text: "Just tested OnRustGram on Windows — instant startup and pure Rust MTProto!".into(),
            timestamp: now - 900,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -900_002,
            msg_id: 202,
            sender_name: "Dmitry".into(),
            sender_id: Some(88),
            text: "Accidentally pasted an internal benchmark here and deleted it 3 seconds later.".into(),
            media_badge: Some("[Document]".into()),
            attachment_name: Some("mtproto_bench_2026.pdf".into()),
            attachment_size: Some(412_680),
            timestamp: now - 640,
            is_deleted: true,
            deleted_at: Some(now - 637),
            ..Default::default()
        },
        StoredMessage {
            chat_id: -900_002,
            msg_id: 203,
            sender_name: "You".into(),
            sender_id: Some(1),
            text: "Nice! And Archive now holds real archived groups & channels, plus paperclip file uploads work too.".into(),
            timestamp: now - 480,
            is_outgoing: true,
            reply_to_msg_id: Some(201),
            ..Default::default()
        },
        StoredMessage {
            chat_id: -900_002,
            msg_id: 204,
            sender_name: "Elena K.".into(),
            sender_id: Some(77),
            text: "Zero-GC MTProto client runs at 14 MB RAM with ACID redb message archival!".into(),
            reactions: vec![
                ReactionEntry { emoji: "🔥".into(), count: 6, chosen: true },
                ReactionEntry { emoji: "👍".into(), count: 4, chosen: false },
                ReactionEntry { emoji: "🦀".into(), count: 3, chosen: false },
            ],
            timestamp: now - 320,
            reply_to_msg_id: Some(201),
            edit_history: vec![EditRevision {
                previous_text: "Zero-GC MTProto client runs at 18 MB RAM!".into(),
                edited_at: now - 300,
            }],
            ..Default::default()
        },
        {
            let (plain, ents) = parse_outgoing_markdown(
                "Check out **OnRustGram** `v0.6.0` — ||secret ghost spoiler|| and source at https://github.com/HanoiClown/OnRustGram\n```rust\nlet ghost = GhostSettings { mark_read_after_reply: true, ..Default::default() };\n```",
            );
            StoredMessage {
                chat_id: -900_002,
                msg_id: 205,
                sender_name: "Elena K.".into(),
                sender_id: Some(77),
                text: plain,
                entities: ents,
                reactions: vec![
                    ReactionEntry { emoji: "❤️".into(), count: 5, chosen: false },
                ],
                webpage: Some(WebPagePreview {
                    url: "https://github.com/HanoiClown/OnRustGram".into(),
                    display_url: "github.com/HanoiClown/OnRustGram".into(),
                    site_name: Some("GitHub".into()),
                    title: Some("HanoiClown/OnRustGram — Pure Rust Desktop Telegram Client".into()),
                    description: Some("Night Mode UI, Ghost Mode, Anti-Delete Media Vault, Edit Diffs & MTProto in pure Rust (GPLv3).".into()),
                }),
                timestamp: now - 210,
                ..Default::default()
            }
        },
        StoredMessage {
            chat_id: -900_002,
            msg_id: 206,
            sender_name: "Dmitry".into(),
            sender_id: Some(88),
            text: String::new(),
            media_badge: Some("[Poll]".into()),
            poll: Some(PollData {
                poll_id: 900_206,
                question: "Which OnRustGram v0.6 feature do you use most?".into(),
                options: vec![
                    PollOptionData {
                        text: "Ghost Mode + Mark Read After Reply".into(),
                        option_bytes: vec![b'0'],
                        voters: 14,
                        chosen: false,
                        correct: false,
                    },
                    PollOptionData {
                        text: "Anti-Delete Vault & Word-Diff Edits".into(),
                        option_bytes: vec![b'1'],
                        voters: 11,
                        chosen: false,
                        correct: false,
                    },
                    PollOptionData {
                        text: "No-Quote Anonymous Forward".into(),
                        option_bytes: vec![b'2'],
                        voters: 7,
                        chosen: false,
                        correct: false,
                    },
                ],
                total_voters: 32,
                closed: false,
                quiz: false,
                multiple_choice: false,
            }),
            timestamp: now - 150,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -1_000_000_900_003,
            msg_id: 301,
            sender_name: "OnRustGram News".into(),
            text: "Ghost Mode, Anti-Delete & File Uploads v0.4 released under GNU GPLv3. Sign in easily by QR Code or Phone Number from ≡ Menu → Add Account.".into(),
            timestamp: now - 900,
            is_outgoing: true,
            ..Default::default()
        },
        StoredMessage {
            chat_id: 900_004,
            msg_id: 401,
            sender_name: "You".into(),
            sender_id: Some(1),
            text: "Tip: Open ≡ Menu → Add Account to scan a Telegram QR code or sign in with your phone number. Drag & drop files or click the paperclip to send attachments!".into(),
            timestamp: now - 1800,
            is_outgoing: true,
            ..Default::default()
        },
        StoredMessage {
            chat_id: 900_005,
            msg_id: 501,
            sender_name: "You".into(),
            sender_id: Some(1),
            text: "See you tomorrow at the lab!".into(),
            timestamp: now - 4200,
            is_outgoing: true,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -900_006,
            msg_id: 601,
            sender_name: "Nurali".into(),
            sender_id: Some(99),
            text: "Uploaded slides for Friday's lecture".into(),
            media_badge: Some("[Document]".into()),
            attachment_name: Some("Lecture_12_Distributed_Systems.pptx".into()),
            attachment_size: Some(2_485_120),
            timestamp: now - 7400,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -1_000_000_910_001,
            msg_id: 801,
            sender_name: "Rust Weekly Digest".into(),
            text: "Rust 1.100 highlights, egui 0.38 native panels, and pure-Rust Telegram MTProto with grammers 0.12.".into(),
            timestamp: now - 600,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -910_002,
            msg_id: 802,
            sender_name: "HR Bot".into(),
            sender_id: Some(501),
            text: "#vacancy #rust Systems Engineer (remote / hybrid) — MTProto & desktop UI experience is a plus.".into(),
            timestamp: now - 2100,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -1_000_000_910_003,
            msg_id: 803,
            sender_name: "OSINT & Security Feed".into(),
            text: "New open-source threat intelligence tools roundup for December 2026.".into(),
            timestamp: now - 5300,
            ..Default::default()
        },
        StoredMessage {
            chat_id: -910_004,
            msg_id: 804,
            sender_name: "Admin".into(),
            sender_id: Some(502),
            text: "Found USB-C charger in room C1.2.235 — pick up at security desk.".into(),
            timestamp: now - 9600,
            ..Default::default()
        },
    ];

    for msg in seed_messages {
        store.upsert_message(msg, true)?;
    }

    store.list_chats()
}

pub fn demo_contacts() -> Vec<ContactEntry> {
    vec![
        ContactEntry {
            peer_id: 900_001,
            access_hash: 0,
            name: "Alex Mercer".into(),
            username: Some("alex_dev".into()),
            status_text: "online".into(),
            is_online: true,
            mutual: true,
        },
        ContactEntry {
            peer_id: 900_005,
            access_hash: 0,
            name: "Dmitry K.".into(),
            username: Some("dmitry_k".into()),
            status_text: "online".into(),
            is_online: true,
            mutual: true,
        },
        ContactEntry {
            peer_id: 900_101,
            access_hash: 0,
            name: "Elena K.".into(),
            username: Some("elena_rs".into()),
            status_text: "last seen just now".into(),
            is_online: false,
            mutual: true,
        },
        ContactEntry {
            peer_id: 900_102,
            access_hash: 0,
            name: "Nurali".into(),
            username: Some("nurali_cs".into()),
            status_text: "last seen 2 minutes ago".into(),
            is_online: false,
            mutual: false,
        },
        ContactEntry {
            peer_id: 900_103,
            access_hash: 0,
            name: "Batyr".into(),
            username: None,
            status_text: "last seen 5 minutes ago".into(),
            is_online: false,
            mutual: true,
        },
        ContactEntry {
            peer_id: 900_104,
            access_hash: 0,
            name: "Daniel".into(),
            username: Some("daniel_dev".into()),
            status_text: "last seen 12 minutes ago".into(),
            is_online: false,
            mutual: true,
        },
    ]
}

pub fn demo_calls() -> Vec<CallLogEntry> {
    vec![
        CallLogEntry {
            peer_id: 900_001,
            name: "Alex Mercer".into(),
            when_label: "Today at 16:40".into(),
            outgoing: true,
            missed: false,
        },
        CallLogEntry {
            peer_id: 900_005,
            name: "Dmitry K.".into(),
            when_label: "Yesterday at 19:15".into(),
            outgoing: false,
            missed: false,
        },
        CallLogEntry {
            peer_id: 900_101,
            name: "Elena K.".into(),
            when_label: "Dec 9 at 14:22".into(),
            outgoing: false,
            missed: true,
        },
        CallLogEntry {
            peer_id: 900_102,
            name: "Nurali".into(),
            when_label: "Dec 6 at 11:05".into(),
            outgoing: true,
            missed: false,
        },
    ]
}

pub fn demo_forum_topics(peer_id: i64) -> Vec<ForumTopicEntry> {
    if peer_id != -900_002 {
        return Vec::new();
    }
    vec![
        ForumTopicEntry {
            id: 1,
            title: "# General".into(),
            unread_count: 3,
            closed: false,
            pinned: true,
            top_message: 206,
        },
        ForumTopicEntry {
            id: 2,
            title: "MTProto & Privacy".into(),
            unread_count: 2,
            closed: false,
            pinned: false,
            top_message: 205,
        },
        ForumTopicEntry {
            id: 3,
            title: "Benchmarks".into(),
            unread_count: 0,
            closed: false,
            pinned: false,
            top_message: 204,
        },
    ]
}

pub fn demo_chat_info(chat: &ChatSummary) -> ChatInfoData {
    let about = match chat.peer_id {
        -900_002 => "Open-source Rust systems engineering & MTProto architecture group (GPLv3).".into(),
        900_001 => "Systems & Rust developer · GMT+5".into(),
        -1_000_000_900_003 => "Official release updates for OnRustGram Desktop (pure Rust).".into(),
        _ => chat
            .pinned_message
            .clone()
            .unwrap_or_else(|| "Telegram chat synced locally in OnRustGram.".into()),
    };
    let members = if chat.kind == ChatKind::Group {
        vec![
            ChatMemberInfo {
                user_id: 77,
                name: "Elena K.".into(),
                username: Some("elena_rs".into()),
                is_admin: true,
                status: "online".into(),
            },
            ChatMemberInfo {
                user_id: 88,
                name: "Dmitry K.".into(),
                username: Some("dmitry_k".into()),
                is_admin: true,
                status: "online".into(),
            },
            ChatMemberInfo {
                user_id: 900_001,
                name: "Alex Mercer".into(),
                username: Some("alex_dev".into()),
                is_admin: false,
                status: "last seen recently".into(),
            },
            ChatMemberInfo {
                user_id: 99,
                name: "Nurali".into(),
                username: Some("nurali_cs".into()),
                is_admin: false,
                status: "last seen 2m ago".into(),
            },
        ]
    } else {
        Vec::new()
    };
    ChatInfoData {
        peer_id: chat.peer_id,
        about,
        online_count: if chat.kind == ChatKind::Group {
            Some(5)
        } else {
            None
        },
        members,
    }
}
