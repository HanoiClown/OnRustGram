use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentTheme {
    AyuViolet,
    TelegramSky,
    GhostEmerald,
    CrimsonPulse,
}

impl AccentTheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::AyuViolet => "Ayu Violet",
            Self::TelegramSky => "Telegram Sky",
            Self::GhostEmerald => "Ghost Emerald",
            Self::CrimsonPulse => "Crimson Pulse",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Self::AyuViolet => egui::Color32::from_rgb(139, 92, 246),
            Self::TelegramSky => egui::Color32::from_rgb(56, 189, 248),
            Self::GhostEmerald => egui::Color32::from_rgb(16, 185, 129),
            Self::CrimsonPulse => egui::Color32::from_rgb(244, 63, 94),
        }
    }

    pub fn bubble_outgoing(self) -> egui::Color32 {
        match self {
            Self::AyuViolet => egui::Color32::from_rgb(67, 46, 122),
            Self::TelegramSky => egui::Color32::from_rgb(27, 79, 114),
            Self::GhostEmerald => egui::Color32::from_rgb(19, 84, 65),
            Self::CrimsonPulse => egui::Color32::from_rgb(112, 34, 52),
        }
    }

    pub fn all() -> [Self; 4] {
        [
            Self::AyuViolet,
            Self::TelegramSky,
            Self::GhostEmerald,
            Self::CrimsonPulse,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GhostSettings {
    /// Master toggle for Ghost Mode privacy suite.
    pub ghost_mode: bool,
    /// Prevent sending read receipts (`messages.readHistory` / `channels.readHistory`).
    pub dont_read_messages: bool,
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

    pub fn suppress_typing(&self) -> bool {
        self.ghost_mode && self.dont_send_typing
    }

    pub fn enforce_offline(&self) -> bool {
        self.ghost_mode && self.stay_offline
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub api_id: String,
    pub api_hash: String,
    pub phone: String,
    pub ghost: GhostSettings,
    pub accent: AccentTheme,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            api_id: String::new(),
            api_hash: String::new(),
            phone: String::new(),
            ghost: GhostSettings::default(),
            accent: AccentTheme::AyuViolet,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    User,
    Group,
    Channel,
    SavedMessages,
}

impl ChatKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::User => "DM",
            Self::Group => "GRP",
            Self::Channel => "CH",
            Self::SavedMessages => "SAVED",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSummary {
    /// Bot-API-style dialog ID (`grammers_session::types::PeerId::bot_api_dialog_id`).
    pub peer_id: i64,
    /// Access hash required for Telegram API calls (0 for basic chats / ambient peers).
    pub access_hash: i64,
    pub kind: ChatKind,
    pub title: String,
    pub username: Option<String>,
    pub unread_count: i32,
    pub last_message_preview: String,
    pub last_timestamp: i64,
    pub deleted_count: usize,
    pub edited_count: usize,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditRevision {
    pub previous_text: String,
    pub edited_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub chat_id: i64,
    pub msg_id: i32,
    pub sender_name: String,
    pub sender_id: Option<i64>,
    pub text: String,
    pub media_badge: Option<String>,
    pub timestamp: i64,
    pub is_outgoing: bool,
    pub reply_to_msg_id: Option<i32>,
    pub is_deleted: bool,
    pub deleted_at: Option<i64>,
    pub edit_history: Vec<EditRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthStage {
    Disconnected,
    Connecting(String),
    AwaitingCode {
        phone: String,
    },
    AwaitingPassword {
        hint: String,
    },
    Authorized {
        user_name: String,
        username: Option<String>,
        user_id: i64,
    },
    DemoMode,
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
        dt.format("%b %d %H:%M").to_string()
    }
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
