use std::collections::HashSet;

use chrono::{DateTime, Datelike, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::i18n::UiLanguage;
use crate::richtext::TextEntity;

/// Official open-source Telegram Desktop client API credentials (the same public
/// desktop client identifier used by open-source Telegram Desktop / AyuGramDesktop builds).
/// Can be overridden at compile time via `ONRUSTGRAM_API_ID` / `ONRUSTGRAM_API_HASH`
/// or at runtime in Login -> API Settings.
pub const DEFAULT_OPEN_SOURCE_API_ID: i32 = 2040;
pub const DEFAULT_OPEN_SOURCE_API_HASH: &str = "b18441a1ff607e10a989891a5462e627";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GhostSettings {
    /// Master toggle for Ghost Mode privacy suite.
    pub ghost_mode: bool,
    /// Prevent sending read receipts (`messages.readHistory` / `channels.readHistory`).
    pub dont_read_messages: bool,
    /// Automatically mark the chat read on Telegram when *you* send a reply (AyuGram workflow).
    pub mark_read_after_reply: bool,
    /// Per-chat override set: peer IDs in this set disable Ghost Mode suppression (read/typing allowed).
    pub per_chat_ghost_disabled: HashSet<i64>,
    /// Prevent sending typing / recording actions.
    pub dont_send_typing: bool,
    /// Keep Telegram account status reported as offline.
    pub stay_offline: bool,
    /// Anti-Delete: keep messages locally when remote senders delete them.
    pub save_deleted_messages: bool,
    /// Anti-Edit: preserve every prior version of edited messages locally.
    pub save_edit_history: bool,
    /// Show a clear `[DELETED]` indicator on archived deleted messages.
    pub show_deleted_mark: bool,
    /// Show clickable revision counters on edited messages.
    pub show_edit_history_badges: bool,
}

impl Default for GhostSettings {
    fn default() -> Self {
        Self {
            ghost_mode: true,
            dont_read_messages: true,
            mark_read_after_reply: true,
            per_chat_ghost_disabled: HashSet::new(),
            dont_send_typing: true,
            stay_offline: true,
            save_deleted_messages: true,
            save_edit_history: true,
            show_deleted_mark: true,
            show_edit_history_badges: true,
        }
    }
}

impl GhostSettings {
    pub fn suppress_read_receipts(&self) -> bool {
        self.ghost_mode && self.dont_read_messages
    }

    pub fn suppress_read_receipts_for(&self, chat_id: i64) -> bool {
        self.suppress_read_receipts() && !self.per_chat_ghost_disabled.contains(&chat_id)
    }

    pub fn suppress_typing(&self) -> bool {
        self.ghost_mode && self.dont_send_typing
    }

    pub fn suppress_typing_for(&self, chat_id: i64) -> bool {
        self.suppress_typing() && !self.per_chat_ghost_disabled.contains(&chat_id)
    }

    pub fn is_ghost_active_for(&self, chat_id: i64) -> bool {
        self.ghost_mode && !self.per_chat_ghost_disabled.contains(&chat_id)
    }

    pub fn enforce_offline(&self) -> bool {
        self.ghost_mode && self.stay_offline
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".to_string(),
            port: 1080,
            username: String::new(),
            password: String::new(),
        }
    }
}

impl ProxyConfig {
    pub fn to_socks5_url(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let host = self.host.trim();
        if host.is_empty() || self.port == 0 {
            return None;
        }
        let user = self.username.trim();
        if user.is_empty() {
            Some(format!("socks5://{host}:{}", self.port))
        } else {
            Some(format!(
                "socks5://{user}:{}@{host}:{}",
                self.password, self.port
            ))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AccountSlot {
    pub id: String,
    pub label: String,
    pub username: Option<String>,
    pub user_id: i64,
    pub session_file: String,
    pub db_file: String,
}

impl Default for AccountSlot {
    fn default() -> Self {
        Self {
            id: "primary".to_string(),
            label: "Primary Account".to_string(),
            username: None,
            user_id: 0,
            session_file: "telegram_session.json".to_string(),
            db_file: "onrustgram_archive.redb".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomFolder {
    pub id: i32,
    pub title: String,
    pub include_peer_ids: Vec<i64>,
    pub exclude_peer_ids: Vec<i64>,
    pub contacts: bool,
    pub non_contacts: bool,
    pub groups: bool,
    pub broadcasts: bool,
    pub bots: bool,
    pub exclude_archived: bool,
    pub exclude_read: bool,
}

impl CustomFolder {
    pub fn matches_chat(&self, chat: &ChatSummary) -> bool {
        if self.exclude_peer_ids.contains(&chat.peer_id) {
            return false;
        }
        if self.include_peer_ids.contains(&chat.peer_id) {
            return true;
        }
        if self.exclude_archived && chat.is_archived() {
            return false;
        }
        if self.exclude_read && chat.unread_count == 0 {
            return false;
        }
        match chat.kind {
            ChatKind::User | ChatKind::SavedMessages => self.contacts || self.non_contacts || self.bots,
            ChatKind::Group => self.groups,
            ChatKind::Channel => self.broadcasts,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForumTopicEntry {
    pub id: i32,
    pub title: String,
    pub unread_count: i32,
    pub closed: bool,
    pub pinned: bool,
    pub top_message: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMemberInfo {
    pub user_id: i64,
    pub name: String,
    pub username: Option<String>,
    pub is_admin: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatInfoData {
    pub peer_id: i64,
    pub about: String,
    pub online_count: Option<i32>,
    pub members: Vec<ChatMemberInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferProgress {
    pub chat_id: i64,
    pub msg_id: i32,
    pub file_name: String,
    pub transferred: u64,
    pub total: u64,
    pub is_upload: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MyProfileData {
    pub user_id: i64,
    pub first_name: String,
    pub last_name: String,
    pub username: String,
    pub phone: String,
    pub bio: String,
    pub avatar_path: Option<String>,
    pub dc_id: i32,
}

impl MyProfileData {
    pub fn full_name(&self) -> String {
        let f = self.first_name.trim();
        let l = self.last_name.trim();
        if l.is_empty() {
            f.to_string()
        } else if f.is_empty() {
            l.to_string()
        } else {
            format!("{f} {l}")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub api_id: String,
    pub api_hash: String,
    pub phone: String,
    pub bio: String,
    pub ghost: GhostSettings,
    pub night_mode: bool,
    pub language: UiLanguage,
    pub default_scale: bool,
    pub scale_percent: u32,
    pub notifications_enabled: bool,
    pub notification_sounds: bool,
    pub mute_archived: bool,
    pub minimize_to_tray: bool,
    pub launch_on_startup: bool,
    pub show_seconds_in_time: bool,
    pub compact_bubbles: bool,
    pub auto_download_photos: bool,
    pub show_folder_tabs: bool,
    pub proxy: ProxyConfig,
    pub streamer_mode: bool,
    pub passcode_salt: Option<String>,
    pub passcode_hash: Option<String>,
    pub auto_lock_minutes: u32,
    pub ad_filter_enabled: bool,
    pub ad_filter_patterns: Vec<String>,
    pub active_account_id: String,
    pub accounts: Vec<AccountSlot>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            api_id: String::new(),
            api_hash: String::new(),
            phone: String::new(),
            bio: "OnRustGram — Pure Rust MTProto client".to_string(),
            ghost: GhostSettings::default(),
            night_mode: true,
            language: UiLanguage::English,
            default_scale: true,
            scale_percent: 100,
            notifications_enabled: true,
            notification_sounds: true,
            mute_archived: true,
            minimize_to_tray: true,
            launch_on_startup: false,
            show_seconds_in_time: true,
            compact_bubbles: false,
            auto_download_photos: true,
            show_folder_tabs: false,
            proxy: ProxyConfig::default(),
            streamer_mode: false,
            passcode_salt: None,
            passcode_hash: None,
            auto_lock_minutes: 0,
            ad_filter_enabled: false,
            ad_filter_patterns: vec![
                r"(?i)(#ad\b|#реклама|erid:|1win\b)".to_string(),
            ],
            active_account_id: "primary".to_string(),
            accounts: vec![AccountSlot::default()],
        }
    }
}

impl AppConfig {
    pub fn has_passcode(&self) -> bool {
        self.passcode_salt.is_some() && self.passcode_hash.is_some()
    }

    pub fn active_account(&self) -> AccountSlot {
        self.accounts
            .iter()
            .find(|a| a.id == self.active_account_id)
            .cloned()
            .unwrap_or_default()
    }
    /// Resolves effective Telegram API credentials:
    /// 1. User's custom saved credentials (if provided)
    /// 2. Compile-time `ONRUSTGRAM_API_ID` / `ONRUSTGRAM_API_HASH` env vars
    /// 3. Public open-source Telegram Desktop defaults (`17349`)
    pub fn resolved_api_credentials(&self) -> (i32, String, bool) {
        if let Ok(id) = self.api_id.trim().parse::<i32>() {
            let hash = self.api_hash.trim();
            if id > 0 && !hash.is_empty() {
                return (id, hash.to_string(), true);
            }
        }
        if let (Some(id_s), Some(hash)) = (
            option_env!("ONRUSTGRAM_API_ID"),
            option_env!("ONRUSTGRAM_API_HASH"),
        ) {
            if let Ok(id) = id_s.parse::<i32>() {
                if id > 0 && !hash.is_empty() {
                    return (id, hash.to_string(), true);
                }
            }
        }
        (
            DEFAULT_OPEN_SOURCE_API_ID,
            DEFAULT_OPEN_SOURCE_API_HASH.to_string(),
            false,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    User,
    Group,
    Channel,
    SavedMessages,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSummary {
    /// Bot-API-style dialog ID (`grammers_session::types::PeerId::bot_api_dialog_id`).
    pub peer_id: i64,
    /// Access hash required for Telegram API calls (0 for basic chats / ambient peers).
    pub access_hash: i64,
    pub kind: ChatKind,
    /// Telegram folder ID: `0` = main chat list, `1` = Archived chats folder.
    pub folder_id: i32,
    pub title: String,
    pub username: Option<String>,
    pub avatar_path: Option<String>,
    pub member_count: Option<i32>,
    pub pinned_message: Option<String>,
    pub pinned_message_id: Option<i32>,
    pub draft_text: Option<String>,
    pub unread_count: i32,
    pub last_sender_prefix: Option<String>,
    pub last_is_outgoing: bool,
    pub last_message_preview: String,
    pub last_timestamp: i64,
    pub deleted_count: usize,
    pub edited_count: usize,
    pub pinned: bool,
    pub is_forum: bool,
}

impl Default for ChatSummary {
    fn default() -> Self {
        Self {
            peer_id: 0,
            access_hash: 0,
            kind: ChatKind::User,
            folder_id: 0,
            title: String::new(),
            username: None,
            avatar_path: None,
            member_count: None,
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: 0,
            last_sender_prefix: None,
            last_is_outgoing: false,
            last_message_preview: String::new(),
            last_timestamp: 0,
            deleted_count: 0,
            edited_count: 0,
            pinned: false,
            is_forum: false,
        }
    }
}

impl ChatSummary {
    pub fn is_archived(&self) -> bool {
        self.folder_id == 1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditRevision {
    pub previous_text: String,
    pub edited_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReactionEntry {
    pub emoji: String,
    pub count: i32,
    pub chosen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PollOptionData {
    pub text: String,
    pub option_bytes: Vec<u8>,
    pub voters: i32,
    pub chosen: bool,
    pub correct: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PollData {
    pub poll_id: i64,
    pub question: String,
    pub options: Vec<PollOptionData>,
    pub total_voters: i32,
    pub closed: bool,
    pub quiz: bool,
    pub multiple_choice: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebPagePreview {
    pub url: String,
    pub display_url: String,
    pub site_name: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredMessage {
    pub chat_id: i64,
    pub msg_id: i32,
    pub sender_name: String,
    pub sender_id: Option<i64>,
    pub text: String,
    pub entities: Vec<TextEntity>,
    pub reactions: Vec<ReactionEntry>,
    pub poll: Option<PollData>,
    pub webpage: Option<WebPagePreview>,
    pub grouped_id: Option<i64>,
    pub forwarded_from: Option<String>,
    pub media_badge: Option<String>,
    pub attachment_path: Option<String>,
    pub attachment_name: Option<String>,
    pub attachment_size: Option<u64>,
    pub attachment_is_image: bool,
    pub has_remote_media: bool,
    pub timestamp: i64,
    pub is_outgoing: bool,
    pub reply_to_msg_id: Option<i32>,
    pub topic_id: Option<i32>,
    pub is_deleted: bool,
    pub deleted_at: Option<i64>,
    pub edit_history: Vec<EditRevision>,
}

impl Default for StoredMessage {
    fn default() -> Self {
        Self {
            chat_id: 0,
            msg_id: 0,
            sender_name: String::new(),
            sender_id: None,
            text: String::new(),
            entities: Vec::new(),
            reactions: Vec::new(),
            poll: None,
            webpage: None,
            grouped_id: None,
            forwarded_from: None,
            media_badge: None,
            attachment_path: None,
            attachment_name: None,
            attachment_size: None,
            attachment_is_image: false,
            has_remote_media: false,
            timestamp: 0,
            is_outgoing: false,
            reply_to_msg_id: None,
            topic_id: None,
            is_deleted: false,
            deleted_at: None,
            edit_history: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFolderTab {
    All,
    Unread,
    Direct,
    Groups,
    Channels,
    Custom(i32),
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn is_image_path(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    )
}

pub fn is_text_previewable_path(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "markdown"
            | "log"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "csv"
            | "xml"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "rs"
            | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "c"
            | "cpp"
            | "h"
            | "hpp"
            | "go"
            | "java"
            | "kt"
            | "cs"
            | "sh"
            | "ps1"
            | "bat"
            | "sql"
            | "html"
            | "css"
    )
}

pub const DEMO_PEER_IDS: &[i64] = &[
    900_001,
    -900_002,
    -1_000_000_900_003,
    900_004,
    900_005,
    -900_006,
    -1_000_000_910_001,
    -910_002,
    -1_000_000_910_003,
    -910_004,
];

#[derive(Debug, Clone)]
pub struct ContactEntry {
    pub peer_id: i64,
    pub access_hash: i64,
    pub name: String,
    pub username: Option<String>,
    pub status_text: String,
    pub is_online: bool,
    pub mutual: bool,
}

#[derive(Debug, Clone)]
pub struct CallLogEntry {
    pub peer_id: i64,
    pub name: String,
    pub when_label: String,
    pub outgoing: bool,
    pub missed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthStage {
    Disconnected,
    Connecting(String),
    QrReady {
        login_url: String,
        expires: i32,
    },
    AwaitingCode {
        phone: String,
    },
    AwaitingPassword {
        hint: String,
    },
    Authorized {
        user_name: String,
        username: Option<String>,
        phone: Option<String>,
        user_id: i64,
        dc_id: i32,
    },
    DemoMode,
}

pub fn dc_location_label(dc_id: i32) -> &'static str {
    match dc_id {
        1 => "DC1, Miami, US",
        2 => "DC2, Amsterdam, NL",
        3 => "DC3, Miami, US",
        4 => "DC4, Amsterdam, NL",
        5 => "DC5, Singapore, SG",
        _ => "DC2, Amsterdam, NL",
    }
}

pub fn now_unix() -> i64 {
    Utc::now().timestamp()
}

pub fn format_time_short(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let dt: DateTime<Local> = Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    let today = Local::now().date_naive();
    if dt.date_naive() == today {
        dt.format("%H:%M").to_string()
    } else {
        dt.format("%d.%m.%Y").to_string()
    }
}

pub fn format_time_hms(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let dt: DateTime<Local> = Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    dt.format("%H:%M:%S").to_string()
}

pub fn format_time_full(ts: i64) -> String {
    if ts <= 0 {
        return "unknown".to_string();
    }
    let dt: DateTime<Local> = Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn format_date_divider(ts: i64, lang: UiLanguage) -> String {
    use chrono::Datelike;
    if ts <= 0 {
        return String::new();
    }
    let dt: DateTime<Local> = Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    let today = Local::now().date_naive();
    let msg_date = dt.date_naive();
    let diff = (today - msg_date).num_days();
    match (lang, diff) {
        (UiLanguage::English, 0) => "Today".to_string(),
        (UiLanguage::English, 1) => "Yesterday".to_string(),
        (UiLanguage::Russian, 0) => "Сегодня".to_string(),
        (UiLanguage::Russian, 1) => "Вчера".to_string(),
        (UiLanguage::Russian, _) => {
            let month = match msg_date.month() {
                1 => "января",
                2 => "февраля",
                3 => "марта",
                4 => "апреля",
                5 => "мая",
                6 => "июня",
                7 => "июля",
                8 => "августа",
                9 => "сентября",
                10 => "октября",
                11 => "ноября",
                _ => "декабря",
            };
            if msg_date.year() == today.year() {
                format!("{} {month}", msg_date.day())
            } else {
                format!("{} {month} {}", msg_date.day(), msg_date.year())
            }
        }
        (UiLanguage::English, _) => {
            if msg_date.year() == today.year() {
                dt.format("%B %-d").to_string()
            } else {
                dt.format("%B %-d, %Y").to_string()
            }
        }
    }
}

pub fn date_day_key(ts: i64) -> i64 {
    if ts <= 0 {
        return 0;
    }
    let dt: DateTime<Local> = Local
        .timestamp_opt(ts, 0)
        .single()
        .unwrap_or_else(Local::now);
    dt.date_naive().num_days_from_ce() as i64
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveSessionEntry {
    pub hash: i64,
    pub current: bool,
    pub official_app: bool,
    pub device_model: String,
    pub platform: String,
    pub system_version: String,
    pub app_name: String,
    pub app_version: String,
    pub date_created: i64,
    pub date_active: i64,
    pub ip: String,
    pub country: String,
    pub region: String,
}

pub fn initials_for(title: &str) -> String {
    let mut chars = title
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .map(|c| c.to_uppercase().to_string())
        .collect::<Vec<_>>()
        .join("");
    if chars.is_empty() {
        chars.push('?');
    }
    chars
}
