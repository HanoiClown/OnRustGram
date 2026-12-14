use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use egui::{
    Align, Align2, Area, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Modifiers,
    Order, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2, pos2,
};
use regex::Regex;
use tokio::sync::mpsc;
use zeroize::Zeroize;

use crate::autostart;
use crate::crypto::{
    decrypt_file_in_place, decrypt_secret_string, derive_key, derive_key_for_verifier,
    encrypt_file_in_place, encrypt_secret_string, generate_salt, hash_passcode_verifier,
    verify_passcode,
};
use crate::demo::{
    demo_calls, demo_chat_info, demo_contacts, demo_forum_topics, seed_demo_sandbox,
};
use crate::i18n::{UiLanguage, strings};
use crate::icons::{
    Icon, icon_button, paint_call_arrow, paint_icon, paint_qr_code, telegram_switch,
};
use crate::models::{
    AccountSlot, ActiveSessionEntry, AppConfig, AuthStage, CallLogEntry, ChatFolderTab,
    ChatInfoData, ChatKind, ChatSummary, ContactEntry, CustomFolder, ForumTopicEntry,
    MyProfileData, StoredMessage, TransferProgress, date_day_key, dc_location_label,
    format_date_divider, format_file_size, format_time_full, format_time_hms, format_time_short,
    initials_for, is_image_path, is_text_previewable_path, now_unix,
};
use crate::richtext::{
    build_diff_layout_job, build_rich_layout_job, extract_code_blocks, extract_urls,
    parse_outgoing_markdown, sanitize_external_url,
};
use crate::session::FileSession;
use crate::storage::ArchiveStore;
use crate::telegram::{
    BackendCommand, BackendEvent, spawn_telegram_backend, toggle_local_reaction,
};
use crate::tray::{
    TrayAction, TrayController, send_desktop_notification, spawn_wake_watcher,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    Main,
    OnRustGram,
    ForensicFeed,
    AdFilters,
    Proxy,
    Passcode,
    ActiveSessions,
    Language,
    Notifications,
    ChatSettings,
    ChatFolders,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChatInfoTab {
    Photos,
    Files,
    Links,
    Deleted,
    Members,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveModal {
    None,
    Settings(SettingsPage),
    Profile,
    ProfileQr,
    Contacts,
    Calls,
    Auth,
    CreateGroup,
    CreateChannel,
    AddContact,
    ForwardPicker,
}

#[derive(Debug, Clone)]
struct PendingAttachment {
    path: PathBuf,
    name: String,
    size: u64,
    is_image: bool,
    send_as_photo: bool,
}

#[derive(Clone, Copy)]
struct TgPalette {
    sidebar_bg: Color32,
    chat_canvas: Color32,
    search_fill: Color32,
    hover_row: Color32,
    active_row: Color32,
    bubble_in: Color32,
    bubble_out: Color32,
    bubble_deleted: Color32,
    accent: Color32,
    switch_on: Color32,
    switch_off: Color32,
    unread_muted: Color32,
    unread_active: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    icon_muted: Color32,
    recessed_band: Color32,
    hairline: Color32,
    empty_pill: Color32,
    info_band: Color32,
}

impl TgPalette {
    fn for_night(night: bool) -> Self {
        if night {
            Self {
                sidebar_bg: Color32::from_rgb(23, 33, 43),     // #17212B
                chat_canvas: Color32::from_rgb(14, 22, 33),    // #0E1621
                search_fill: Color32::from_rgb(36, 47, 61),    // #242F3D
                hover_row: Color32::from_rgb(32, 43, 54),      // #202B36
                active_row: Color32::from_rgb(43, 82, 120),    // #2B5278
                bubble_in: Color32::from_rgb(24, 37, 51),      // #182533
                bubble_out: Color32::from_rgb(43, 82, 120),    // #2B5278
                bubble_deleted: Color32::from_rgb(56, 26, 36), // subtle crimson night
                accent: Color32::from_rgb(94, 181, 247),       // #5EB5F7
                switch_on: Color32::from_rgb(82, 136, 193),    // #5288C1
                switch_off: Color32::from_rgb(66, 80, 96),     // #425060
                unread_muted: Color32::from_rgb(62, 84, 106),  // #3E546A
                unread_active: Color32::from_rgb(82, 136, 193),
                text_primary: Color32::from_rgb(245, 245, 245),
                text_secondary: Color32::from_rgb(127, 145, 164), // #7F91A4
                icon_muted: Color32::from_rgb(127, 145, 164),
                recessed_band: Color32::from_rgb(14, 22, 33),  // #0E1621
                hairline: Color32::from_rgb(16, 25, 33),       // #101921
                empty_pill: Color32::from_rgb(30, 44, 58),     // #1E2C3A
                info_band: Color32::from_rgb(32, 43, 54),      // #202B36
            }
        } else {
            Self {
                sidebar_bg: Color32::from_rgb(255, 255, 255),
                chat_canvas: Color32::from_rgb(228, 236, 242),
                search_fill: Color32::from_rgb(241, 243, 245),
                hover_row: Color32::from_rgb(241, 243, 245),
                active_row: Color32::from_rgb(65, 159, 217),
                bubble_in: Color32::from_rgb(255, 255, 255),
                bubble_out: Color32::from_rgb(239, 253, 222),
                bubble_deleted: Color32::from_rgb(255, 232, 235),
                accent: Color32::from_rgb(42, 142, 206),
                switch_on: Color32::from_rgb(65, 159, 217),
                switch_off: Color32::from_rgb(186, 196, 206),
                unread_muted: Color32::from_rgb(188, 198, 208),
                unread_active: Color32::from_rgb(65, 159, 217),
                text_primary: Color32::from_rgb(24, 28, 34),
                text_secondary: Color32::from_rgb(112, 124, 138),
                icon_muted: Color32::from_rgb(118, 130, 144),
                recessed_band: Color32::from_rgb(236, 240, 244),
                hairline: Color32::from_rgb(225, 230, 235),
                empty_pill: Color32::from_rgb(188, 204, 218),
                info_band: Color32::from_rgb(241, 244, 248),
            }
        }
    }
}

pub struct OnRustGramApp {
    _runtime: tokio::runtime::Runtime,
    root_store: ArchiveStore,
    store: ArchiveStore,
    data_dir: PathBuf,
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
    evt_rx: mpsc::UnboundedReceiver<BackendEvent>,
    tray: Option<TrayController>,
    tray_initialized: bool,
    scroll_to_bottom_now: bool,

    auth_stage: AuthStage,

    // Navigation & modals
    drawer_open: bool,
    drawer_accounts_expanded: bool,
    viewing_archive: bool,
    active_folder_tab: ChatFolderTab,
    active_modal: ActiveModal,

    // Auth & modal form inputs
    auth_use_phone: bool,
    show_api_override: bool,
    auth_error: Option<String>,
    code_input: String,
    password_input: String,
    editing_bio: bool,
    settings_search_open: bool,
    settings_search: String,
    contacts_sort_alpha: bool,
    new_group_title: String,
    new_group_members: HashSet<i64>,
    new_channel_title: String,
    new_channel_about: String,
    new_contact_first: String,
    new_contact_last: String,
    new_contact_phone: String,

    // Data
    chats: Vec<ChatSummary>,
    selected_chat_id: Option<i64>,
    messages_by_chat: HashMap<i64, Vec<StoredMessage>>,
    expanded_edit_history: HashSet<(i64, i32)>,
    contacts: Vec<ContactEntry>,
    calls: Vec<CallLogEntry>,

    // Attachments, inline previews, avatars & viewers
    pending_attachments: Vec<PendingAttachment>,
    image_textures: HashMap<String, egui::TextureHandle>,
    lightbox_textures: HashMap<String, egui::TextureHandle>,
    avatar_textures: HashMap<String, egui::TextureHandle>,
    failed_image_paths: HashSet<String>,
    text_preview_cache: HashMap<String, (String, usize)>,
    lightbox_image: Option<(String, String)>,
    lightbox_zoom: f32,
    text_viewer: Option<(String, String, String)>,

    // Search, composer & filters
    chat_search: String,
    focus_chat_search: bool,
    contacts_search: String,
    message_search: String,
    show_chat_search_bar: bool,
    show_deleted_only: bool,
    emoji_picker_open: bool,
    composer_text: String,
    reply_to_msg: Option<(i32, String)>,
    editing_msg: Option<(i32, String)>,

    // Phase B: Spoilers, multi-select, forwarding, jump-to-message, pagination, typing, forensics
    revealed_spoilers: HashSet<(i64, i32)>,
    selected_msg_ids: HashSet<i32>,
    forward_source_chat: Option<ChatSummary>,
    forward_msg_ids: Vec<i32>,
    forward_drop_author: bool,
    forward_search: String,
    scroll_to_msg_id: Option<i32>,
    highlight_msg: Option<(i32, f64)>,
    loading_older_chat: Option<i64>,
    exhausted_older_chats: HashSet<i64>,
    typing_indicators: HashMap<i64, (String, String, f64)>,
    forensic_filter: u8,
    forensic_search: String,

    // Phase C: Chat Info panel, Custom Folders, Forum Topics, Transfers, Passcode, Ad Filter, Proxy
    app_locked: bool,
    unlock_input: String,
    unlock_error: Option<String>,
    passcode_new_input: String,
    passcode_confirm_input: String,
    active_crypto_key: Option<[u8; 32]>,
    chat_info_open: bool,
    chat_info_tab: ChatInfoTab,
    chat_info_cache: HashMap<i64, ChatInfoData>,
    custom_folders: Vec<CustomFolder>,
    forum_topics: HashMap<i64, Vec<ForumTopicEntry>>,
    selected_topic_id: Option<i32>,
    active_transfers: HashMap<(i64, i32), TransferProgress>,
    compiled_ad_regexes: Vec<Regex>,
    new_ad_pattern: String,
    revealed_filtered_msgs: HashSet<(i64, i32)>,
    proxy_port_str: String,
    show_proxy_in_auth: bool,

    // Sandbox simulator counter
    demo_next_msg_id: i32,

    // Toast / status
    toast: Option<(String, bool)>,
    toast_expires_at: f64,
    stats_total: usize,
    stats_deleted: usize,
    stats_edited: usize,

    // v1.1.0: Global @username search, live profile editing, jitter-free scaling, tray notice
    my_profile: MyProfileData,
    profile_edit_first: String,
    profile_edit_last: String,
    profile_edit_bio: String,
    profile_edit_username: String,
    global_search_results: Vec<ChatSummary>,
    global_search_sent_query: String,
    global_search_last_edit: f64,
    global_search_in_flight: bool,
    pending_scale_percent: u32,
    tray_hint_shown: bool,

    // v1.2.1: Security hardening & Active Sessions manager
    active_sessions: Vec<ActiveSessionEntry>,
    failed_unlock_attempts: u32,
    unlock_locked_until: f64,
    last_activity_unix: f64,
}

impl OnRustGramApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        runtime: tokio::runtime::Runtime,
        root_store: ArchiveStore,
        data_dir: PathBuf,
    ) -> Self {
        let mut config = root_store.load_config().unwrap_or_default();
        if config.accounts.is_empty() {
            config.accounts.push(AccountSlot::default());
        }
        let active_slot = config.active_account();
        let store = if active_slot.db_file == "onrustgram_archive.redb" {
            root_store.clone()
        } else {
            ArchiveStore::open(data_dir.join(&active_slot.db_file))
                .unwrap_or_else(|_| root_store.clone())
        };
        let session_path = data_dir.join(&active_slot.session_file);
        let app_locked = config.has_passcode();
        let has_saved_session =
            !app_locked && FileSession::load_or_create(&session_path).has_saved_auth();
        let proxy_port_str = config.proxy.port.to_string();
        let initial_proxy = config.proxy.to_socks5_url();

        let (cmd_tx, evt_rx) = spawn_telegram_backend(
            &runtime,
            store.clone(),
            data_dir.clone(),
            session_path,
            config.ghost.clone(),
            config.auto_download_photos,
            initial_proxy,
            cc.egui_ctx.clone(),
        );

        let mut chats = store.list_chats().unwrap_or_default();
        let mut auth_stage = AuthStage::DemoMode;

        if has_saved_session {
            let (api_id, api_hash, _) = config.resolved_api_credentials();
            let _ = cmd_tx.send(BackendCommand::Connect {
                api_id,
                api_hash,
                phone: config.phone.clone(),
            });
            auth_stage = AuthStage::Connecting("Restoring saved MTProto session...".into());
        } else if !app_locked && (chats.is_empty() || !chats.iter().any(ChatSummary::is_archived)) {
            // Seed sandbox data (also upgrades older local demo DBs to include the real Archive folder)
            if let Ok(seeded) = seed_demo_sandbox(&store) {
                chats = seeded;
            }
        }

        let mut messages_by_chat = HashMap::new();
        if !app_locked {
            for c in &chats {
                if let Ok(msgs) = store.get_messages(c.peer_id) {
                    messages_by_chat.insert(c.peer_id, msgs);
                }
            }
        }
        let (stats_total, stats_deleted, stats_edited) = store.stats().unwrap_or((0, 0, 0));

        let mut expanded_edit_history = HashSet::new();
        expanded_edit_history.insert((900_001, 104));

        let compiled_ad_regexes: Vec<Regex> = config
            .ad_filter_patterns
            .iter()
            .filter_map(|p| Regex::new(p).ok())
            .collect();

        apply_theme(&cc.egui_ctx, config.night_mode);
        let init_zoom = if config.default_scale {
            1.0
        } else {
            (config.scale_percent as f32 / 100.0).clamp(0.75, 1.5)
        };
        cc.egui_ctx.set_zoom_factor(init_zoom);
        let pending_scale_percent = config.scale_percent;
        spawn_wake_watcher(cc.egui_ctx.clone(), data_dir.clone());
        #[cfg(target_os = "macos")]
        let (tray, tray_initialized) = (None, false);
        #[cfg(not(target_os = "macos"))]
        let (tray, tray_initialized) = (TrayController::try_new(cc.egui_ctx.clone()), true);

        Self {
            _runtime: runtime,
            root_store,
            store,
            data_dir,
            config,
            cmd_tx,
            evt_rx,
            tray,
            tray_initialized,
            scroll_to_bottom_now: false,
            auth_stage,
            drawer_open: false,
            drawer_accounts_expanded: true,
            viewing_archive: false,
            active_folder_tab: ChatFolderTab::All,
            active_modal: ActiveModal::None,
            auth_use_phone: false,
            show_api_override: false,
            auth_error: None,
            code_input: String::new(),
            password_input: String::new(),
            editing_bio: false,
            settings_search_open: false,
            settings_search: String::new(),
            contacts_sort_alpha: false,
            new_group_title: String::new(),
            new_group_members: HashSet::new(),
            new_channel_title: String::new(),
            new_channel_about: String::new(),
            new_contact_first: String::new(),
            new_contact_last: String::new(),
            new_contact_phone: String::new(),
            chats,
            // Start cleanly with no chat selected — matching Telegram Desktop's initial state!
            selected_chat_id: None,
            messages_by_chat,
            expanded_edit_history,
            contacts: demo_contacts(),
            calls: demo_calls(),
            pending_attachments: Vec::new(),
            image_textures: HashMap::new(),
            lightbox_textures: HashMap::new(),
            avatar_textures: HashMap::new(),
            failed_image_paths: HashSet::new(),
            text_preview_cache: HashMap::new(),
            lightbox_image: None,
            lightbox_zoom: 1.0,
            text_viewer: None,
            chat_search: String::new(),
            focus_chat_search: false,
            contacts_search: String::new(),
            message_search: String::new(),
            show_chat_search_bar: false,
            show_deleted_only: false,
            emoji_picker_open: false,
            composer_text: String::new(),
            reply_to_msg: None,
            editing_msg: None,
            revealed_spoilers: HashSet::new(),
            selected_msg_ids: HashSet::new(),
            forward_source_chat: None,
            forward_msg_ids: Vec::new(),
            forward_drop_author: false,
            forward_search: String::new(),
            scroll_to_msg_id: None,
            highlight_msg: None,
            loading_older_chat: None,
            exhausted_older_chats: HashSet::new(),
            typing_indicators: HashMap::new(),
            forensic_filter: 0,
            forensic_search: String::new(),
            app_locked,
            unlock_input: String::new(),
            unlock_error: None,
            passcode_new_input: String::new(),
            passcode_confirm_input: String::new(),
            active_crypto_key: None,
            chat_info_open: false,
            chat_info_tab: ChatInfoTab::Photos,
            chat_info_cache: HashMap::new(),
            custom_folders: Vec::new(),
            forum_topics: HashMap::new(),
            selected_topic_id: None,
            active_transfers: HashMap::new(),
            compiled_ad_regexes,
            new_ad_pattern: String::new(),
            revealed_filtered_msgs: HashSet::new(),
            proxy_port_str,
            show_proxy_in_auth: false,
            demo_next_msg_id: 700,
            toast: None,
            toast_expires_at: 0.0,
            stats_total,
            stats_deleted,
            stats_edited,
            my_profile: MyProfileData::default(),
            profile_edit_first: String::new(),
            profile_edit_last: String::new(),
            profile_edit_bio: String::new(),
            profile_edit_username: String::new(),
            global_search_results: Vec::new(),
            global_search_sent_query: String::new(),
            global_search_last_edit: 0.0,
            global_search_in_flight: false,
            pending_scale_percent,
            tray_hint_shown: false,
            active_sessions: Vec::new(),
            failed_unlock_attempts: 0,
            unlock_locked_until: 0.0,
            last_activity_unix: now_unix() as f64,
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        self.toast = Some((msg.into(), is_err));
        self.toast_expires_at = now_unix() as f64 + if is_err { 7.0 } else { 4.2 };
    }

    fn palette(&self) -> TgPalette {
        TgPalette::for_night(self.config.night_mode)
    }

    fn current_account_display(&self) -> (String, String, String, i64, i32) {
        let (name, user, phone, uid, dc) = match &self.auth_stage {
            AuthStage::Authorized {
                user_name,
                username,
                phone,
                user_id,
                dc_id,
            } => (
                user_name.clone(),
                username
                    .as_ref()
                    .map(|u| format!("@{u}"))
                    .unwrap_or_else(|| "@telegram_user".into()),
                phone.clone().unwrap_or_else(|| self.config.phone.clone()),
                *user_id,
                *dc_id,
            ),
            _ => (
                "OnRustGram User".into(),
                "@onrustgram".into(),
                if self.config.phone.is_empty() {
                    "Not linked yet".into()
                } else {
                    self.config.phone.clone()
                },
                514_883_319,
                2,
            ),
        };
        if self.config.streamer_mode {
            (
                name,
                "@•••••••• (Streamer)".into(),
                "+•• ••• ••• •• ••".into(),
                uid,
                dc,
            )
        } else {
            (name, user, phone, uid, dc)
        }
    }

    fn drain_backend_events(&mut self) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                BackendEvent::AuthChanged(stage) => {
                    if let AuthStage::Authorized {
                        ref user_name,
                        ref username,
                        user_id,
                        ..
                    } = stage
                    {
                        let was_authorized =
                            matches!(self.auth_stage, AuthStage::Authorized { .. });
                        if self.active_modal == ActiveModal::Auth {
                            self.active_modal = ActiveModal::None;
                        }
                        if !was_authorized {
                            self.toast = None;
                        }
                        self.auth_error = None;
                        if let Some(slot) = self
                            .config
                            .accounts
                            .iter_mut()
                            .find(|a| a.id == self.config.active_account_id)
                        {
                            slot.label = user_name.clone();
                            slot.username = username.clone();
                            slot.user_id = user_id;
                            self.save_config_secure();
                        }
                    } else if matches!(
                        stage,
                        AuthStage::QrReady { .. }
                            | AuthStage::AwaitingCode { .. }
                            | AuthStage::AwaitingPassword { .. }
                    ) {
                        self.auth_error = None;
                    }
                    self.auth_stage = stage;
                }
                BackendEvent::Status(msg) => {
                    self.show_toast(msg, false);
                }
                BackendEvent::Error(err) => {
                    if err.contains("API_ID") || err.contains("my.telegram.org") {
                        self.show_api_override = true;
                    }
                    if self.active_modal == ActiveModal::Auth {
                        self.auth_error = Some(err);
                    } else {
                        self.show_toast(err, true);
                    }
                }
                BackendEvent::DialogsUpdated(chats) => {
                    if let Some(sel) = self.selected_chat_id {
                        if !chats.iter().any(|c| c.peer_id == sel) {
                            self.selected_chat_id = None;
                        }
                    }
                    self.chats = chats;
                }
                BackendEvent::ContactsUpdated(contacts) => {
                    self.contacts = contacts;
                }
                BackendEvent::MessagesUpdated { chat_id, messages } => {
                    self.messages_by_chat.insert(chat_id, messages);
                }
                BackendEvent::OlderMessagesLoaded {
                    chat_id,
                    fetched_count,
                    messages,
                } => {
                    if self.loading_older_chat == Some(chat_id) {
                        self.loading_older_chat = None;
                    }
                    if fetched_count == 0 {
                        self.exhausted_older_chats.insert(chat_id);
                    }
                    self.messages_by_chat.insert(chat_id, messages);
                }
                BackendEvent::TypingIndicator {
                    chat_id,
                    sender_name,
                    action,
                } => {
                    let expires = now_unix() as f64 + 6.0;
                    self.typing_indicators
                        .insert(chat_id, (sender_name, action, expires));
                }
                BackendEvent::ChatInfoLoaded(info) => {
                    self.chat_info_cache.insert(info.peer_id, info);
                }
                BackendEvent::DialogFiltersUpdated(folders) => {
                    self.custom_folders = folders;
                }
                BackendEvent::ForumTopicsLoaded { chat_id, topics } => {
                    self.forum_topics.insert(chat_id, topics);
                }
                BackendEvent::GlobalSearchResults { query, results } => {
                    if query.trim().eq_ignore_ascii_case(self.chat_search.trim()) {
                        self.global_search_results = results;
                    }
                    self.global_search_in_flight = false;
                }
                BackendEvent::MyProfileLoaded(profile) => {
                    if profile.user_id != 0 {
                        self.config.bio = profile.bio.clone();
                    }
                    if !self.editing_bio {
                        self.profile_edit_first = profile.first_name.clone();
                        self.profile_edit_last = profile.last_name.clone();
                        self.profile_edit_bio = profile.bio.clone();
                        self.profile_edit_username = profile.username.clone();
                    }
                    self.my_profile = profile;
                }
                BackendEvent::ActiveSessionsLoaded(sessions) => {
                    self.active_sessions = sessions;
                }
                BackendEvent::TransferProgress(tp) => {
                    self.active_transfers.insert((tp.chat_id, tp.msg_id), tp);
                }
                BackendEvent::TransferFinished { chat_id, msg_id } => {
                    self.active_transfers.remove(&(chat_id, msg_id));
                }
                BackendEvent::IncomingNotification {
                    chat_id,
                    title,
                    sender,
                    preview,
                } => {
                    if self.config.notifications_enabled && !self.config.streamer_mode && !self.app_locked {
                        let is_arch = self
                            .chats
                            .iter()
                            .find(|c| c.peer_id == chat_id)
                            .is_some_and(ChatSummary::is_archived);
                        if !(self.config.mute_archived && is_arch) {
                            let body = if sender == title || sender.is_empty() {
                                preview
                            } else {
                                format!("{sender}: {preview}")
                            };
                            send_desktop_notification(title, body);
                        }
                    }
                }
                BackendEvent::ArchiveStats {
                    total,
                    deleted,
                    edited,
                } => {
                    self.stats_total = total;
                    self.stats_deleted = deleted;
                    self.stats_edited = edited;
                }
            }
        }
    }

    fn save_config_secure(&self) {
        let mut cfg = self.config.clone();
        if let Some(key) = self.active_crypto_key.as_ref() {
            if !cfg.proxy.password.is_empty() {
                if let Ok(enc) = encrypt_secret_string(&cfg.proxy.password, key) {
                    cfg.proxy.password = enc;
                }
            }
        }
        let _ = self.root_store.save_config(&cfg);
    }

    fn open_url_safe(&mut self, ctx: &egui::Context, raw_url: &str) {
        if let Some(safe) = sanitize_external_url(raw_url) {
            ctx.open_url(egui::OpenUrl::new_tab(safe));
        } else {
            let tr = strings(self.config.language);
            self.show_toast(tr.security_blocked_url, true);
        }
    }

    fn open_file_safe(&mut self, path: &std::path::Path) {
        if !path.is_dir() && is_dangerous_executable_path(path) {
            reveal_path_in_os(path);
            let tr = strings(self.config.language);
            self.show_toast(tr.security_blocked_exec, true);
        } else {
            open_path_in_os(path);
        }
    }

    fn persist_config(&mut self, ctx: &egui::Context) {
        apply_theme(ctx, self.config.night_mode);
        let zoom = if self.config.default_scale {
            1.0
        } else {
            (self.config.scale_percent as f32 / 100.0).clamp(0.75, 1.5)
        };
        ctx.set_zoom_factor(zoom);
        self.save_config_secure();
        let _ = self
            .cmd_tx
            .send(BackendCommand::UpdateGhostSettings(self.config.ghost.clone()));
        let _ = self
            .cmd_tx
            .send(BackendCommand::UpdateAutoDownload(self.config.auto_download_photos));
        let _ = self
            .cmd_tx
            .send(BackendCommand::UpdateProxy(self.config.proxy.to_socks5_url()));
        self.compile_ad_filters();
    }

    fn compile_ad_filters(&mut self) {
        self.compiled_ad_regexes = self
            .config
            .ad_filter_patterns
            .iter()
            .filter_map(|p| Regex::new(p).ok())
            .collect();
    }

    fn matches_ad_filter(&self, text: &str) -> bool {
        if !self.config.ad_filter_enabled || text.is_empty() {
            return false;
        }
        self.compiled_ad_regexes.iter().any(|re| re.is_match(text))
    }

    fn switch_to_account(&mut self, slot_id: &str) {
        if self.config.active_account_id == slot_id {
            return;
        }
        let Some(slot) = self.config.accounts.iter().find(|a| a.id == slot_id).cloned() else {
            return;
        };
        self.config.active_account_id = slot.id.clone();
        self.save_config_secure();

        let new_store = if slot.db_file == "onrustgram_archive.redb" {
            self.root_store.clone()
        } else {
            ArchiveStore::open(self.data_dir.join(&slot.db_file))
                .unwrap_or_else(|_| self.root_store.clone())
        };
        let session_path = self.data_dir.join(&slot.session_file);

        self.store = new_store.clone();
        self.selected_chat_id = None;
        self.selected_topic_id = None;
        self.chat_info_open = false;
        self.messages_by_chat.clear();
        self.custom_folders.clear();
        self.forum_topics.clear();
        self.chats = self.store.list_chats().unwrap_or_default();
        for c in &self.chats {
            if let Ok(msgs) = self.store.get_messages(c.peer_id) {
                self.messages_by_chat.insert(c.peer_id, msgs);
            }
        }
        let (t, d, e) = self.store.stats().unwrap_or((0, 0, 0));
        self.stats_total = t;
        self.stats_deleted = d;
        self.stats_edited = e;

        let (api_id, _, _) = self.config.resolved_api_credentials();
        let _ = self.cmd_tx.send(BackendCommand::SwitchAccount {
            session_path,
            store: new_store,
            api_id,
        });
    }

    fn add_new_account_slot(&mut self) {
        let idx = self.config.accounts.len() + 1;
        let id = format!("account_{}_{}", idx, now_unix() % 10_000);
        let slot = AccountSlot {
            id: id.clone(),
            label: format!("Account #{idx}"),
            username: None,
            user_id: 0,
            session_file: format!("sessions/{id}.json"),
            db_file: format!("archives/{id}.redb"),
        };
        self.config.accounts.push(slot);
        self.save_config_secure();
        self.switch_to_account(&id);
        self.open_auth_modal();
    }

    fn lock_app_now(&mut self) {
        if !self.config.has_passcode() {
            self.active_modal = ActiveModal::Settings(SettingsPage::Passcode);
            self.toast = Some(("Set a local passcode first to lock OnRustGram.".into(), false));
            return;
        }
        self.save_config_secure();
        if let Some(mut key) = self.active_crypto_key.take() {
            for acc in &self.config.accounts {
                let p = self.data_dir.join(&acc.session_file);
                let _ = encrypt_file_in_place(&p, &key);
            }
            key.zeroize();
        }
        let _ = self.cmd_tx.send(BackendCommand::SetSessionCryptoKey(None));
        let _ = self.cmd_tx.send(BackendCommand::Disconnect);
        self.messages_by_chat.clear();
        self.composer_text.clear();
        self.active_sessions.clear();
        self.selected_chat_id = None;
        self.app_locked = true;
        self.unlock_input.clear();
        self.unlock_error = None;
        self.drawer_open = false;
        self.active_modal = ActiveModal::None;
    }

    fn attempt_unlock(&mut self) {
        let now_f = now_unix() as f64;
        if now_f < self.unlock_locked_until {
            let rem = (self.unlock_locked_until - now_f).ceil() as u64;
            self.unlock_error = Some(format!(
                "Too many wrong attempts. Please wait {rem}s."
            ));
            self.unlock_input.clear();
            return;
        }

        let (Some(salt), Some(hash)) = (
            self.config.passcode_salt.as_deref(),
            self.config.passcode_hash.as_deref(),
        ) else {
            self.app_locked = false;
            return;
        };
        let mut entered = self.unlock_input.trim().to_string();
        let ok = verify_passcode(&entered, salt, hash);
        if ok {
            let key = derive_key_for_verifier(&entered, salt, Some(hash));
            entered.zeroize();
            self.failed_unlock_attempts = 0;
            self.unlock_locked_until = 0.0;
            self.last_activity_unix = now_f;

            // Decrypt saved proxy password in RAM if encrypted at rest
            if let Ok(pw) = decrypt_secret_string(&self.config.proxy.password, &key) {
                self.config.proxy.password = pw;
            }
            let _ = self
                .cmd_tx
                .send(BackendCommand::UpdateProxy(self.config.proxy.to_socks5_url()));

            // Keep all session files encrypted on disk; FileSession decrypts strictly in RAM!
            for acc in &self.config.accounts {
                let p = self.data_dir.join(&acc.session_file);
                let _ = encrypt_file_in_place(&p, &key);
            }
            let _ = self
                .cmd_tx
                .send(BackendCommand::SetSessionCryptoKey(Some(key)));
            self.active_crypto_key = Some(key);
            self.app_locked = false;
            self.unlock_input.clear();
            self.unlock_error = None;

            // Reload local chat messages into RAM now that user unlocked
            self.refresh_local_state();

            // Restore active session strictly in memory using the active key
            let active_slot = self.config.active_account();
            let sess_path = self.data_dir.join(&active_slot.session_file);
            if matches!(self.auth_stage, AuthStage::DemoMode | AuthStage::Disconnected) {
                if FileSession::load_or_create_with_key(&sess_path, Some(key)).has_saved_auth() {
                    let (api_id, api_hash, _) = self.config.resolved_api_credentials();
                    let _ = self.cmd_tx.send(BackendCommand::Connect {
                        api_id,
                        api_hash,
                        phone: self.config.phone.clone(),
                    });
                    self.auth_stage =
                        AuthStage::Connecting("Unlocked! Restoring encrypted Telegram session...".into());
                } else if self.chats.is_empty() {
                    if let Ok(seeded) = seed_demo_sandbox(&self.store) {
                        self.chats = seeded;
                        self.refresh_local_state();
                    }
                }
            }
        } else {
            entered.zeroize();
            self.failed_unlock_attempts = self.failed_unlock_attempts.saturating_add(1);
            let cooldown = match self.failed_unlock_attempts {
                0..=2 => 0.0,
                3..=4 => 5.0,
                5..=6 => 15.0,
                7..=9 => 30.0,
                _ => 60.0,
            };
            if cooldown > 0.0 {
                self.unlock_locked_until = now_f + cooldown;
                self.unlock_error = Some(format!(
                    "Incorrect passcode. Locked for {}s.",
                    cooldown as u64
                ));
            } else {
                self.unlock_error = Some("Incorrect passcode. Try again.".into());
            }
            self.unlock_input.clear();
        }
    }

    fn set_new_passcode(&mut self, pass: &str) {
        let salt = generate_salt();
        let hash = hash_passcode_verifier(pass, &salt);
        let key = derive_key(pass, &salt);
        self.config.passcode_salt = Some(salt);
        self.config.passcode_hash = Some(hash);
        self.active_crypto_key = Some(key);
        self.last_activity_unix = now_unix() as f64;
        // Immediately encrypt all account sessions on disk and keep FileSession encrypted at rest!
        for acc in &self.config.accounts {
            let p = self.data_dir.join(&acc.session_file);
            let _ = encrypt_file_in_place(&p, &key);
        }
        let _ = self
            .cmd_tx
            .send(BackendCommand::SetSessionCryptoKey(Some(key)));
        self.save_config_secure();
        self.show_toast(
            "Local passcode enabled (Argon2id + always-encrypted ChaCha20-Poly1305 sessions).",
            false,
        );
    }

    fn clear_passcode(&mut self) {
        let _ = self.cmd_tx.send(BackendCommand::SetSessionCryptoKey(None));
        if let Some(mut key) = self.active_crypto_key.take() {
            for acc in &self.config.accounts {
                let p = self.data_dir.join(&acc.session_file);
                let _ = decrypt_file_in_place(&p, &key);
            }
            key.zeroize();
        }
        self.config.passcode_salt = None;
        self.config.passcode_hash = None;
        self.config.auto_lock_minutes = 0;
        self.app_locked = false;
        self.save_config_secure();
        self.show_toast("Local passcode removed.", false);
    }

    fn select_chat(&mut self, chat: ChatSummary) {
        // Persist unsent draft for the previous chat before switching
        if let Some(prev_id) = self.selected_chat_id {
            if prev_id != chat.peer_id && self.editing_msg.is_none() {
                let draft = if self.composer_text.trim().is_empty() {
                    None
                } else {
                    Some(self.composer_text.clone())
                };
                let _ = self.store.set_chat_draft(prev_id, draft.clone());
                if let Some(prev_chat) = self.chats.iter_mut().find(|c| c.peer_id == prev_id) {
                    prev_chat.draft_text = draft;
                }
            }
        }

        let chat_id = chat.peer_id;
        self.selected_chat_id = Some(chat_id);
        self.selected_topic_id = None;
        self.reply_to_msg = None;
        self.editing_msg = None;
        self.selected_msg_ids.clear();
        self.composer_text = chat.draft_text.clone().unwrap_or_default();

        if let Ok(local_msgs) = self.store.get_messages(chat_id) {
            self.messages_by_chat.insert(chat_id, local_msgs);
        }

        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self
                .cmd_tx
                .send(BackendCommand::LoadMessages { chat: chat.clone() });
            if chat.is_forum {
                let _ = self
                    .cmd_tx
                    .send(BackendCommand::LoadForumTopics { chat: chat.clone() });
            }
            if self.chat_info_open {
                let _ = self
                    .cmd_tx
                    .send(BackendCommand::LoadChatInfo { chat });
            }
        } else {
            if chat.is_forum && !self.forum_topics.contains_key(&chat_id) {
                let topics = demo_forum_topics(chat_id);
                if !topics.is_empty() {
                    self.forum_topics.insert(chat_id, topics);
                }
            }
            if !self.chat_info_cache.contains_key(&chat_id) {
                self.chat_info_cache.insert(chat_id, demo_chat_info(&chat));
            }
            if !self.config.ghost.suppress_read_receipts_for(chat_id) {
                let _ = self.store.clear_unread(chat_id);
                self.refresh_local_state();
            }
        }
    }

    fn open_or_create_contact_chat(&mut self, contact: &ContactEntry) {
        if let Some(existing) = self.chats.iter().find(|c| c.peer_id == contact.peer_id).cloned() {
            self.select_chat(existing);
            return;
        }
        let summary = ChatSummary {
            peer_id: contact.peer_id,
            access_hash: contact.access_hash,
            kind: ChatKind::User,
            title: contact.name.clone(),
            username: contact.username.clone(),
            last_timestamp: now_unix(),
            ..Default::default()
        };
        let _ = self.store.upsert_chat(summary.clone());
        self.refresh_local_state();
        self.select_chat(summary);
    }

    fn refresh_local_state(&mut self) {
        if let Ok(chats) = self.store.list_chats() {
            self.chats = chats;
        }
        if let Some(chat_id) = self.selected_chat_id {
            if let Ok(msgs) = self.store.get_messages(chat_id) {
                self.messages_by_chat.insert(chat_id, msgs);
            }
        }
        if let Ok((t, d, e)) = self.store.stats() {
            self.stats_total = t;
            self.stats_deleted = d;
            self.stats_edited = e;
        }
    }

    fn open_auth_modal(&mut self) {
        self.active_modal = ActiveModal::Auth;
        let needs_qr = matches!(self.auth_stage, AuthStage::DemoMode | AuthStage::Disconnected);
        if needs_qr && !self.auth_use_phone {
            self.start_qr_login();
        }
    }

    fn start_qr_login(&mut self) {
        self.auth_use_phone = false;
        self.auth_error = None;
        let (api_id, api_hash, _) = self.config.resolved_api_credentials();
        let _ = self.store.save_config(&self.config);
        let _ = self
            .cmd_tx
            .send(BackendCommand::StartQrLogin { api_id, api_hash });
    }

    fn set_chat_archived(&mut self, chat: ChatSummary, archived: bool) {
        let folder_id = if archived { 1 } else { 0 };
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self
                .cmd_tx
                .send(BackendCommand::SetArchived { chat, archived });
        } else {
            let _ = self.store.set_chat_folder(chat.peer_id, folder_id);
            self.refresh_local_state();
            self.toast = Some((
                if archived {
                    format!("Archived '{}'.", chat.title)
                } else {
                    format!("Moved '{}' back to main chats.", chat.title)
                },
                false,
            ));
        }
    }

    fn selected_chat(&self) -> Option<ChatSummary> {
        let id = self.selected_chat_id?;
        self.chats.iter().find(|c| c.peer_id == id).cloned()
    }

    fn queue_attachment_paths(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if !path.is_file() {
                continue;
            }
            if self.pending_attachments.iter().any(|p| p.path == path) {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let is_image = is_image_path(&path);
            self.pending_attachments.push(PendingAttachment {
                path,
                name,
                size,
                is_image,
                send_as_photo: is_image,
            });
        }
    }

    fn pick_attachments(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Attach files or photos to OnRustGram")
            .pick_files()
        {
            self.queue_attachment_paths(paths);
        }
    }

    fn get_or_load_image_texture(
        &mut self,
        ctx: &egui::Context,
        path_str: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.image_textures.get(path_str) {
            return Some(tex.clone());
        }
        if self.failed_image_paths.contains(path_str) {
            return None;
        }
        let path = std::path::Path::new(path_str);
        if !path.is_file() {
            self.failed_image_paths.insert(path_str.to_string());
            return None;
        }
        match image::open(path) {
            Ok(img) => {
                let thumb = img.thumbnail(360, 360).to_rgba8();
                let size = [thumb.width() as usize, thumb.height() as usize];
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, thumb.as_raw());
                let handle = ctx.load_texture(
                    format!("att_{path_str}"),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.image_textures.insert(path_str.to_string(), handle.clone());
                Some(handle)
            }
            Err(_) => {
                self.failed_image_paths.insert(path_str.to_string());
                None
            }
        }
    }

    fn get_or_load_lightbox_texture(
        &mut self,
        ctx: &egui::Context,
        path_str: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.lightbox_textures.get(path_str) {
            return Some(tex.clone());
        }
        let path = std::path::Path::new(path_str);
        if !path.is_file() {
            return None;
        }
        let img = image::open(path).ok()?;
        let resized = img.thumbnail(1600, 1200).to_rgba8();
        let size = [resized.width() as usize, resized.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, resized.as_raw());
        let handle = ctx.load_texture(
            format!("lb_{path_str}"),
            color_image,
            egui::TextureOptions::LINEAR,
        );
        self.lightbox_textures
            .insert(path_str.to_string(), handle.clone());
        Some(handle)
    }

    fn get_or_load_avatar_texture(
        &mut self,
        ctx: &egui::Context,
        path_str: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.avatar_textures.get(path_str) {
            return Some(tex.clone());
        }
        if self.failed_image_paths.contains(path_str) {
            return None;
        }
        let path = std::path::Path::new(path_str);
        if !path.is_file() {
            return None;
        }
        match image::open(path) {
            Ok(img) => {
                let mut sq = img.resize_to_fill(88, 88, image::imageops::FilterType::Triangle).to_rgba8();
                let center = 43.5f32;
                let radius_sq = 43.0f32 * 43.0f32;
                for (x, y, px) in sq.enumerate_pixels_mut() {
                    let dx = x as f32 - center;
                    let dy = y as f32 - center;
                    if dx * dx + dy * dy > radius_sq {
                        px[3] = 0;
                    }
                }
                let color_image = egui::ColorImage::from_rgba_unmultiplied([88, 88], sq.as_raw());
                let handle = ctx.load_texture(
                    format!("av_{path_str}"),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                self.avatar_textures
                    .insert(path_str.to_string(), handle.clone());
                Some(handle)
            }
            Err(_) => {
                self.failed_image_paths.insert(path_str.to_string());
                None
            }
        }
    }

    fn get_or_load_text_preview(&mut self, path_str: &str) -> Option<(String, usize)> {
        if let Some(cached) = self.text_preview_cache.get(path_str) {
            return Some(cached.clone());
        }
        let path = std::path::Path::new(path_str);
        if !path.is_file() || !is_text_previewable_path(path) {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let cap = bytes.len().min(65_536);
        let text = String::from_utf8_lossy(&bytes[..cap]);
        let all_lines: Vec<&str> = text.lines().collect();
        let total_lines = all_lines.len().max(1);
        let preview = all_lines
            .iter()
            .take(12)
            .map(|l| truncate_str(l, 72))
            .collect::<Vec<_>>()
            .join("\n");
        let entry = (preview, total_lines);
        self.text_preview_cache
            .insert(path_str.to_string(), entry.clone());
        Some(entry)
    }

    fn paste_clipboard_image(&mut self) -> bool {
        let Ok(mut cb) = arboard::Clipboard::new() else {
            return false;
        };
        let Ok(img_data) = cb.get_image() else {
            return false;
        };
        let Some(rgba) = image::RgbaImage::from_raw(
            img_data.width as u32,
            img_data.height as u32,
            img_data.bytes.into_owned(),
        ) else {
            return false;
        };
        let clip_dir = self.data_dir.join("cache").join("clipboard");
        let _ = std::fs::create_dir_all(&clip_dir);
        let file = clip_dir.join(format!("screenshot_{}.png", now_unix()));
        if rgba.save(&file).is_ok() {
            self.queue_attachment_paths(vec![file]);
            self.toast = Some(("Pasted screenshot from clipboard!".into(), false));
            true
        } else {
            false
        }
    }

    fn send_current_message(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };

        // If editing an existing message, save the edit instead of creating a new message
        if let Some((edit_id, _)) = self.editing_msg.take() {
            let new_text = self.composer_text.trim().to_string();
            self.composer_text.clear();
            if new_text.is_empty() {
                return;
            }
            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                let _ = self.cmd_tx.send(BackendCommand::EditMessage {
                    chat,
                    msg_id: edit_id,
                    new_text,
                });
            } else if let Some(mut existing) = self
                .messages_by_chat
                .get(&chat.peer_id)
                .and_then(|v| v.iter().find(|m| m.msg_id == edit_id).cloned())
            {
                let (plain, ents) = parse_outgoing_markdown(&new_text);
                existing.text = plain;
                existing.entities = ents;
                let _ = self
                    .store
                    .upsert_message(existing, self.config.ghost.save_edit_history);
                self.expanded_edit_history.insert((chat.peer_id, edit_id));
                self.refresh_local_state();
            }
            return;
        }

        let text = self.composer_text.trim().to_string();
        let attachments = std::mem::take(&mut self.pending_attachments);
        if text.is_empty() && attachments.is_empty() {
            return;
        }
        let reply_to = self.reply_to_msg.as_ref().map(|(id, _)| *id);
        self.composer_text.clear();
        let _ = self.store.set_chat_draft(chat.peer_id, None);
        self.reply_to_msg = None;
        self.emoji_picker_open = false;

        if !attachments.is_empty() {
            for (idx, att) in attachments.into_iter().enumerate() {
                let caption = if idx == 0 { text.clone() } else { String::new() };
                let r_id = if idx == 0 { reply_to } else { None };
                match &self.auth_stage {
                    AuthStage::Authorized { .. } => {
                        let _ = self.cmd_tx.send(BackendCommand::SendFile {
                            chat: chat.clone(),
                            path: att.path,
                            caption,
                            reply_to: r_id,
                            send_as_photo: att.send_as_photo,
                        });
                    }
                    _ => {
                        self.demo_next_msg_id += 1;
                        let badge = if att.is_image && att.send_as_photo {
                            "[Photo]".to_string()
                        } else {
                            "[Document]".to_string()
                        };
                        let (plain_cap, cap_ents) = parse_outgoing_markdown(&caption);
                        let msg = StoredMessage {
                            chat_id: chat.peer_id,
                            msg_id: self.demo_next_msg_id,
                            sender_name: "You".into(),
                            sender_id: Some(1),
                            text: plain_cap,
                            entities: cap_ents,
                            media_badge: Some(badge),
                            attachment_path: Some(att.path.to_string_lossy().into_owned()),
                            attachment_name: Some(att.name.clone()),
                            attachment_size: Some(att.size),
                            attachment_is_image: att.is_image && att.send_as_photo,
                            has_remote_media: false,
                            timestamp: now_unix(),
                            is_outgoing: true,
                            reply_to_msg_id: r_id,
                            ..Default::default()
                        };
                        let _ = self
                            .store
                            .upsert_message(msg, self.config.ghost.save_edit_history);
                        if self.config.ghost.mark_read_after_reply
                            || !self.config.ghost.suppress_read_receipts_for(chat.peer_id)
                        {
                            let _ = self.store.clear_unread(chat.peer_id);
                        }
                        self.refresh_local_state();
                        self.toast = Some((
                            format!("Attached and sent '{}' ({}).", att.name, format_file_size(att.size)),
                            false,
                        ));
                    }
                }
            }
            return;
        }

        match &self.auth_stage {
            AuthStage::Authorized { .. } => {
                let _ = self.cmd_tx.send(BackendCommand::SendMessage {
                    chat,
                    text,
                    reply_to,
                });
            }
            _ => {
                self.demo_next_msg_id += 1;
                let (plain, ents) = parse_outgoing_markdown(&text);
                let msg = StoredMessage {
                    chat_id: chat.peer_id,
                    msg_id: self.demo_next_msg_id,
                    sender_name: "You".into(),
                    sender_id: Some(1),
                    text: plain,
                    entities: ents,
                    timestamp: now_unix(),
                    is_outgoing: true,
                    reply_to_msg_id: reply_to,
                    ..Default::default()
                };
                let _ = self
                    .store
                    .upsert_message(msg, self.config.ghost.save_edit_history);
                if self.config.ghost.mark_read_after_reply
                    || !self.config.ghost.suppress_read_receipts_for(chat.peer_id)
                {
                    let _ = self.store.clear_unread(chat.peer_id);
                }
                self.refresh_local_state();
            }
        }
    }

    fn toggle_reaction(
        &mut self,
        chat: ChatSummary,
        msg_id: i32,
        emoji: String,
        currently_chosen: bool,
    ) {
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self.cmd_tx.send(BackendCommand::SendReaction {
                chat,
                msg_id,
                emoji,
                remove: currently_chosen,
            });
        } else if let Some(m) = self
            .messages_by_chat
            .get(&chat.peer_id)
            .and_then(|list| list.iter().find(|x| x.msg_id == msg_id).cloned())
        {
            let updated = toggle_local_reaction(m.reactions, &emoji, currently_chosen);
            let _ = self
                .store
                .update_message_reactions(chat.peer_id, msg_id, updated);
            self.refresh_local_state();
        }
    }

    fn vote_poll(&mut self, chat: ChatSummary, msg_id: i32, option_bytes: Vec<u8>) {
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self.cmd_tx.send(BackendCommand::VotePoll {
                chat,
                msg_id,
                options: vec![option_bytes],
            });
        } else if let Some(mut poll) = self
            .messages_by_chat
            .get(&chat.peer_id)
            .and_then(|list| list.iter().find(|x| x.msg_id == msg_id))
            .and_then(|m| m.poll.clone())
        {
            if poll.closed {
                return;
            }
            if !poll.multiple_choice {
                for opt in &mut poll.options {
                    if opt.chosen {
                        opt.chosen = false;
                        opt.voters = (opt.voters - 1).max(0);
                        poll.total_voters = (poll.total_voters - 1).max(0);
                    }
                }
            }
            if let Some(target) = poll.options.iter_mut().find(|o| o.option_bytes == option_bytes) {
                if !target.chosen {
                    target.chosen = true;
                    target.voters += 1;
                    poll.total_voters += 1;
                }
            }
            let _ = self.store.update_message_poll(chat.peer_id, msg_id, poll);
            self.refresh_local_state();
        }
    }

    fn open_forward_picker(
        &mut self,
        from_chat: ChatSummary,
        mut msg_ids: Vec<i32>,
        drop_author: bool,
    ) {
        msg_ids.sort_unstable();
        msg_ids.dedup();
        if msg_ids.is_empty() {
            return;
        }
        self.forward_source_chat = Some(from_chat);
        self.forward_msg_ids = msg_ids;
        self.forward_drop_author = drop_author;
        self.forward_search.clear();
        self.active_modal = ActiveModal::ForwardPicker;
    }

    fn execute_forward(&mut self, to_chat: ChatSummary) {
        let Some(from_chat) = self.forward_source_chat.take() else {
            return;
        };
        let msg_ids = std::mem::take(&mut self.forward_msg_ids);
        let drop_author = self.forward_drop_author;
        self.selected_msg_ids.clear();
        self.active_modal = ActiveModal::None;
        if msg_ids.is_empty() {
            return;
        }

        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self.cmd_tx.send(BackendCommand::ForwardMessages {
                from_chat,
                to_chat,
                msg_ids,
                drop_author,
            });
        } else {
            let source_msgs = self
                .messages_by_chat
                .get(&from_chat.peer_id)
                .cloned()
                .unwrap_or_default();
            let mut forwarded_count = 0usize;
            for mid in msg_ids {
                if let Some(orig) = source_msgs.iter().find(|m| m.msg_id == mid) {
                    self.demo_next_msg_id += 1;
                    let mut copy = orig.clone();
                    copy.chat_id = to_chat.peer_id;
                    copy.msg_id = self.demo_next_msg_id;
                    copy.sender_name = "You".into();
                    copy.sender_id = Some(1);
                    copy.is_outgoing = true;
                    copy.timestamp = now_unix();
                    copy.reply_to_msg_id = None;
                    copy.is_deleted = false;
                    copy.deleted_at = None;
                    copy.edit_history.clear();
                    copy.forwarded_from = if drop_author {
                        None
                    } else {
                        Some(orig.sender_name.clone())
                    };
                    let _ = self
                        .store
                        .upsert_message(copy, self.config.ghost.save_edit_history);
                    forwarded_count += 1;
                }
            }
            self.refresh_local_state();
            let mode = if drop_author {
                "without author (No-Quote)"
            } else {
                "with attribution"
            };
            self.toast = Some((
                format!(
                    "Forwarded {forwarded_count} message(s) to '{}' {mode}.",
                    to_chat.title
                ),
                false,
            ));
        }
    }

    fn jump_to_message(&mut self, chat_id: i64, msg_id: i32, now_sec: f64) {
        if self.selected_chat_id != Some(chat_id) {
            if let Some(chat) = self.chats.iter().find(|c| c.peer_id == chat_id).cloned() {
                self.select_chat(chat);
            }
        }
        self.scroll_to_msg_id = Some(msg_id);
        self.highlight_msg = Some((msg_id, now_sec + 2.0));
    }

    fn load_older_messages(&mut self, chat: ChatSummary) {
        if self.loading_older_chat == Some(chat.peer_id)
            || self.exhausted_older_chats.contains(&chat.peer_id)
        {
            return;
        }
        let oldest = self
            .messages_by_chat
            .get(&chat.peer_id)
            .and_then(|v| v.iter().map(|m| m.msg_id).min())
            .unwrap_or(0);
        if oldest <= 1 {
            self.exhausted_older_chats.insert(chat.peer_id);
            return;
        }
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            self.loading_older_chat = Some(chat.peer_id);
            let _ = self.cmd_tx.send(BackendCommand::LoadOlderMessages {
                chat,
                offset_id: oldest,
            });
        } else {
            self.exhausted_older_chats.insert(chat.peer_id);
            self.toast = Some(("All local messages are loaded.".into(), false));
        }
    }

    fn delete_message(&mut self, chat: ChatSummary, msg_id: i32) {
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self
                .cmd_tx
                .send(BackendCommand::DeleteMessage { chat, msg_id });
        } else {
            let channel_arg = if chat.kind == ChatKind::Channel {
                Some(chat.peer_id)
            } else {
                None
            };
            let _ = self.store.mark_messages_deleted(
                channel_arg,
                &[msg_id],
                self.config.ghost.save_deleted_messages,
            );
            self.refresh_local_state();
        }
    }

    fn pin_message(&mut self, chat: ChatSummary, msg_id: i32, preview: String) {
        let snippet = if preview.trim().is_empty() {
            format!("Pinned message #{msg_id}")
        } else {
            preview.replace('\n', " ")
        };
        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self.cmd_tx.send(BackendCommand::PinMessage {
                chat,
                msg_id,
                text_preview: snippet,
            });
        } else {
            let _ = self.store.set_chat_pinned_message_with_id(
                chat.peer_id,
                Some(msg_id),
                Some(snippet),
            );
            self.refresh_local_state();
            self.toast = Some((format!("Pinned message #{msg_id}."), false));
        }
    }

    fn demo_simulate_incoming(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };
        self.demo_next_msg_id += 1;
        let id = self.demo_next_msg_id;
        let msg = StoredMessage {
            chat_id: chat.peer_id,
            msg_id: id,
            sender_name: chat.title.clone(),
            sender_id: Some(chat.peer_id),
            text: format!(
                "Incoming message #{id}: test Edit Last or Delete Last to verify OnRustGram archiving."
            ),
            timestamp: now_unix(),
            ..Default::default()
        };
        let _ = self
            .store
            .upsert_message(msg, self.config.ghost.save_edit_history);
        self.refresh_local_state();
    }

    fn demo_simulate_edit_last(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };
        let Some(msgs) = self.messages_by_chat.get(&chat.peer_id) else {
            return;
        };
        let Some(mut target) = msgs.iter().rev().find(|m| !m.is_deleted).cloned() else {
            return;
        };
        let rev = target.edit_history.len() + 2;
        let base = target
            .text
            .split(" [edited v")
            .next()
            .unwrap_or(&target.text)
            .to_string();
        target.text = format!("{base} [edited v{rev}]");
        let msg_id = target.msg_id;
        let _ = self
            .store
            .upsert_message(target, self.config.ghost.save_edit_history);
        self.expanded_edit_history.insert((chat.peer_id, msg_id));
        self.refresh_local_state();
    }

    fn demo_simulate_delete_last(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };
        let Some(msgs) = self.messages_by_chat.get(&chat.peer_id) else {
            return;
        };
        let Some(target) = msgs.iter().rev().find(|m| !m.is_deleted).cloned() else {
            return;
        };
        let channel_arg = if chat.kind == ChatKind::Channel {
            Some(chat.peer_id)
        } else {
            None
        };
        let _ = self.store.mark_messages_deleted(
            channel_arg,
            &[target.msg_id],
            self.config.ghost.save_deleted_messages,
        );
        self.refresh_local_state();
    }

    fn export_chat(&mut self, chat_id: i64) {
        let export_dir = self.data_dir.join("exports");
        let _ = std::fs::create_dir_all(&export_dir);
        let file = export_dir.join(format!("chat_{}_{}.json", chat_id, now_unix()));
        match self.store.export_chat_json(chat_id, &file) {
            Ok(n) => {
                self.toast = Some((
                    format!("Exported {n} archived messages to {}", file.display()),
                    false,
                ));
            }
            Err(e) => {
                self.toast = Some((format!("Export failed: {e}"), true));
            }
        }
    }

    // ─── Screenshot 1: Left Sidebar (Hamburger + Pill Search + Flat Chat Rows) ──

    fn render_sidebar(&mut self, ui: &mut Ui) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let mut clicked_chat: Option<ChatSummary> = None;
        let mut toggle_archive: Option<(ChatSummary, bool)> = None;
        let mut mark_read_chat: Option<ChatSummary> = None;
        let mut export_chat_id: Option<i64> = None;

        let archived_chats: Vec<ChatSummary> = self
            .chats
            .iter()
            .filter(|c| c.is_archived())
            .cloned()
            .collect();
        let main_chats: Vec<ChatSummary> = self
            .chats
            .iter()
            .filter(|c| !c.is_archived())
            .cloned()
            .collect();
        let main_unread_total: i32 = main_chats.iter().map(|c| c.unread_count.max(0)).sum();
        let archived_unread_total: i32 = archived_chats.iter().map(|c| c.unread_count.max(0)).sum();

        egui::Panel::left("tg_sidebar")
            .resizable(true)
            .default_size(340.0)
            .min_size(270.0)
            .max_size(460.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .inner_margin(Margin::ZERO)
                    .stroke(Stroke::new(1.0, pal.hairline)),
            )
            .show(ui, |ui| {
                if self.viewing_archive {
                    // Screenshot 2: Archive folder header (← + blue unread pill + "Archive" + ⋮)
                    Frame::new()
                        .fill(pal.sidebar_bg)
                        .inner_margin(Margin::symmetric(10, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (back_rect, back_resp) =
                                    ui.allocate_exact_size(Vec2::new(40.0, 32.0), Sense::click());
                                let arrow_col = if back_resp.hovered() {
                                    pal.text_primary
                                } else {
                                    pal.icon_muted
                                };
                                paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        pos2(back_rect.left() + 14.0, back_rect.center().y + 2.0),
                                        Vec2::splat(20.0),
                                    ),
                                    Icon::Back,
                                    arrow_col,
                                );
                                // Blue main-unread indicator pill perched above the back arrow (exact Screenshot 2!)
                                if main_unread_total > 0 {
                                    let badge_txt = if main_unread_total > 99 {
                                        "..99".to_string()
                                    } else {
                                        format!("..{main_unread_total}")
                                    };
                                    let bw = (badge_txt.len() as f32 * 6.0 + 10.0).max(24.0);
                                    let br = Rect::from_min_size(
                                        pos2(back_rect.left() + 14.0, back_rect.top() - 2.0),
                                        Vec2::new(bw, 15.0),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        CornerRadius::same(8),
                                        pal.unread_active,
                                    );
                                    ui.painter().text(
                                        br.center(),
                                        Align2::CENTER_CENTER,
                                        badge_txt,
                                        FontId::proportional(9.5),
                                        Color32::WHITE,
                                    );
                                }
                                if back_resp.clicked() {
                                    self.viewing_archive = false;
                                }

                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(tr.archived_chats)
                                        .size(15.5)
                                        .strong()
                                        .color(pal.text_primary),
                                );

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let dots_resp = icon_button(
                                        ui,
                                        Icon::DotsVertical,
                                        28.0,
                                        pal.icon_muted,
                                        pal.text_primary,
                                    );
                                    dots_resp.context_menu(|ui| {
                                        if ui.button(tr.read_all_on_server).clicked() {
                                            for c in &archived_chats {
                                                let _ = self.store.clear_unread(c.peer_id);
                                            }
                                            self.refresh_local_state();
                                            ui.close();
                                        }
                                    });
                                    if dots_resp.clicked() {
                                        self.viewing_archive = false;
                                    }
                                });
                            });
                        });
                } else {
                    // Main view header: Hamburger button + rounded search pill
                    Frame::new()
                        .fill(pal.sidebar_bg)
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let menu_resp = icon_button(
                                    ui,
                                    Icon::Hamburger,
                                    32.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                );
                                if menu_resp.clicked() {
                                    self.drawer_open = !self.drawer_open;
                                }
                                ui.add_space(6.0);

                                Frame::new()
                                    .fill(pal.search_fill)
                                    .corner_radius(CornerRadius::same(16))
                                    .inner_margin(Margin::symmetric(12, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let w = (ui.available_width()
                                                - if self.chat_search.is_empty() {
                                                    0.0
                                                } else {
                                                    22.0
                                                })
                                            .max(80.0);
                                            let search_resp = ui.add(
                                                TextEdit::singleline(&mut self.chat_search)
                                                    .frame(Frame::NONE)
                                                    .hint_text(
                                                        RichText::new(tr.search)
                                                            .color(pal.text_secondary),
                                                    )
                                                    .desired_width(w),
                                            );
                                            if self.focus_chat_search {
                                                search_resp.request_focus();
                                                self.focus_chat_search = false;
                                            }
                                            let now_t = ui.input(|i| i.time);
                                            if search_resp.changed() {
                                                self.global_search_last_edit = now_t;
                                                if self.chat_search.trim().is_empty() {
                                                    self.global_search_results.clear();
                                                    self.global_search_sent_query.clear();
                                                    self.global_search_in_flight = false;
                                                }
                                            }
                                            let enter_search = search_resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(Key::Enter));
                                            let trimmed_q = self.chat_search.trim().to_string();
                                            let clean_len = trimmed_q
                                                .trim_start_matches('@')
                                                .chars()
                                                .count();
                                            if matches!(
                                                self.auth_stage,
                                                AuthStage::Authorized { .. }
                                            ) && clean_len >= 2
                                                && trimmed_q != self.global_search_sent_query
                                                && (enter_search
                                                    || (now_t - self.global_search_last_edit)
                                                        >= 0.32)
                                            {
                                                self.global_search_sent_query = trimmed_q.clone();
                                                self.global_search_in_flight = true;
                                                let _ = self.cmd_tx.send(
                                                    BackendCommand::SearchGlobal {
                                                        query: trimmed_q,
                                                    },
                                                );
                                            } else if matches!(
                                                self.auth_stage,
                                                AuthStage::Authorized { .. }
                                            ) && clean_len >= 2
                                                && trimmed_q != self.global_search_sent_query
                                            {
                                                ui.ctx().request_repaint_after(
                                                    std::time::Duration::from_millis(120),
                                                );
                                            }

                                            if !self.chat_search.is_empty()
                                                && icon_button(
                                                    ui,
                                                    Icon::Close,
                                                    18.0,
                                                    pal.icon_muted,
                                                    pal.text_primary,
                                                )
                                                .clicked()
                                            {
                                                self.chat_search.clear();
                                                self.global_search_results.clear();
                                                self.global_search_sent_query.clear();
                                                self.global_search_in_flight = false;
                                            }
                                        });
                                    });
                            });
                        });

                    // Optional Chat Folder Tabs bar (toggled in Settings -> Chat Folders)
                    if self.config.show_folder_tabs || !self.custom_folders.is_empty() {
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .inner_margin(Margin {
                                left: 10,
                                right: 10,
                                top: 0,
                                bottom: 6,
                            })
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                    for (tab, label) in [
                                        (ChatFolderTab::All, tr.tab_all),
                                        (ChatFolderTab::Unread, tr.tab_unread),
                                        (ChatFolderTab::Direct, tr.tab_direct),
                                        (ChatFolderTab::Groups, tr.tab_groups),
                                        (ChatFolderTab::Channels, tr.tab_channels),
                                    ] {
                                        let active = self.active_folder_tab == tab;
                                        let btn = egui::Button::new(
                                            RichText::new(label).size(11.5).color(if active {
                                                Color32::WHITE
                                            } else {
                                                pal.text_secondary
                                            }),
                                        )
                                        .fill(if active {
                                            pal.switch_on
                                        } else {
                                            pal.search_fill
                                        })
                                        .corner_radius(CornerRadius::same(10));
                                        if ui.add(btn).clicked() {
                                            self.active_folder_tab = tab;
                                        }
                                    }
                                    for cf in &self.custom_folders {
                                        let tab = ChatFolderTab::Custom(cf.id);
                                        let active = self.active_folder_tab == tab;
                                        let btn = egui::Button::new(
                                            RichText::new(&cf.title).size(11.5).color(if active {
                                                Color32::WHITE
                                            } else {
                                                pal.accent
                                            }),
                                        )
                                        .fill(if active {
                                            pal.switch_on
                                        } else {
                                            pal.search_fill
                                        })
                                        .corner_radius(CornerRadius::same(10));
                                        if ui.add(btn).clicked() {
                                            self.active_folder_tab = tab;
                                        }
                                    }
                                });
                            });
                    }
                }

                let query = self.chat_search.trim().to_lowercase();
                let query_no_at = query.trim_start_matches('@');
                let source_list: &[ChatSummary] = if self.viewing_archive {
                    &archived_chats
                } else if !query.is_empty() {
                    &self.chats
                } else {
                    &main_chats
                };

                let folder_tab = if self.viewing_archive
                    || (!self.config.show_folder_tabs && self.custom_folders.is_empty())
                {
                    ChatFolderTab::All
                } else {
                    self.active_folder_tab
                };

                let filtered: Vec<ChatSummary> = source_list
                    .iter()
                    .filter(|c| {
                        let tab_ok = match folder_tab {
                            ChatFolderTab::All => true,
                            ChatFolderTab::Unread => c.unread_count > 0,
                            ChatFolderTab::Direct => {
                                matches!(c.kind, ChatKind::User | ChatKind::SavedMessages)
                            }
                            ChatFolderTab::Groups => c.kind == ChatKind::Group,
                            ChatFolderTab::Channels => c.kind == ChatKind::Channel,
                            ChatFolderTab::Custom(fid) => self
                                .custom_folders
                                .iter()
                                .find(|f| f.id == fid)
                                .is_none_or(|f| f.matches_chat(c)),
                        };
                        tab_ok
                            && (query.is_empty()
                                || c.title.to_lowercase().contains(&query)
                                || (!query_no_at.is_empty()
                                    && c.title.to_lowercase().contains(query_no_at))
                                || (!query_no_at.is_empty()
                                    && c.username
                                        .as_deref()
                                        .unwrap_or("")
                                        .to_lowercase()
                                        .contains(query_no_at))
                                || c.last_message_preview.to_lowercase().contains(&query))
                    })
                    .cloned()
                    .collect();

                ScrollArea::vertical()
                    .id_salt(if self.viewing_archive {
                        "tg_archive_dialog_list"
                    } else {
                        "tg_dialog_list"
                    })
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;

                        // Screenshot 3: Real Archive folder row showing comma-separated archived group/channel titles!
                        if !self.viewing_archive && query.is_empty() && !archived_chats.is_empty() {
                            let titles_preview = archived_chats
                                .iter()
                                .map(|c| c.title.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            let badge_count = if archived_unread_total > 0 {
                                archived_unread_total as usize
                            } else {
                                archived_chats.len()
                            };
                            let archive_resp = self.paint_archive_row(
                                ui,
                                pal,
                                tr.archived_chats,
                                &titles_preview,
                                badge_count,
                            );
                            if archive_resp.clicked() {
                                self.viewing_archive = true;
                            }
                        }

                        if self.viewing_archive && filtered.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(tr.no_archived_chats)
                                        .size(13.0)
                                        .color(pal.text_secondary),
                                );
                            });
                        }

                        let sidebar_ctx = ui.ctx().clone();
                        let mut clicked_global: Option<ChatSummary> = None;
                        let local_ids: HashSet<i64> =
                            filtered.iter().map(|c| c.peer_id).collect();
                        for chat in filtered {
                            let is_selected = self.selected_chat_id == Some(chat.peer_id);
                            let av_tex = chat
                                .avatar_path
                                .as_deref()
                                .and_then(|p| self.get_or_load_avatar_texture(&sidebar_ctx, p));
                            let resp =
                                self.paint_dialog_row(ui, &chat, is_selected, pal, av_tex.as_ref());
                            if resp.clicked() {
                                clicked_chat = Some(chat.clone());
                            }
                            let chat_for_menu = chat.clone();
                            resp.context_menu(|ui| {
                                let arch_label = if chat_for_menu.is_archived() {
                                    tr.unarchive_chat
                                } else {
                                    tr.archive_chat
                                };
                                if ui.button(arch_label).clicked() {
                                    toggle_archive =
                                        Some((chat_for_menu.clone(), !chat_for_menu.is_archived()));
                                    ui.close();
                                }
                                if chat_for_menu.unread_count > 0
                                    && ui.button(tr.send_read_receipt).clicked()
                                {
                                    mark_read_chat = Some(chat_for_menu.clone());
                                    ui.close();
                                }
                                if ui.button(tr.export_archive).clicked() {
                                    export_chat_id = Some(chat_for_menu.peer_id);
                                    ui.close();
                                }
                            });
                        }

                        // Global Telegram @username / public channel search results
                        if !self.viewing_archive && !query.is_empty() {
                            let global_only: Vec<ChatSummary> = self
                                .global_search_results
                                .iter()
                                .filter(|c| !local_ids.contains(&c.peer_id))
                                .cloned()
                                .collect();
                            if self.global_search_in_flight
                                || !global_only.is_empty()
                                || (matches!(self.auth_stage, AuthStage::Authorized { .. })
                                    && query_no_at.chars().count() >= 2)
                            {
                                let hdr_w = ui.available_width();
                                let (hdr_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(hdr_w, 28.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    hdr_rect,
                                    CornerRadius::ZERO,
                                    pal.info_band,
                                );
                                let hdr_text = if self.global_search_in_flight {
                                    format!("{} …", tr.global_search_header)
                                } else {
                                    tr.global_search_header.to_string()
                                };
                                ui.painter().text(
                                    pos2(hdr_rect.left() + 14.0, hdr_rect.center().y),
                                    Align2::LEFT_CENTER,
                                    hdr_text,
                                    FontId::proportional(11.5),
                                    pal.accent,
                                );
                                if self.global_search_in_flight && global_only.is_empty() {
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(14, 10))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(tr.searching_global)
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                            );
                                        });
                                } else if global_only.is_empty()
                                    && matches!(self.auth_stage, AuthStage::Authorized { .. })
                                {
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(14, 10))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(tr.no_global_results)
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                            );
                                        });
                                } else {
                                    for gchat in global_only {
                                        let is_selected =
                                            self.selected_chat_id == Some(gchat.peer_id);
                                        let av_tex = gchat.avatar_path.as_deref().and_then(|p| {
                                            self.get_or_load_avatar_texture(&sidebar_ctx, p)
                                        });
                                        let resp = self.paint_dialog_row(
                                            ui,
                                            &gchat,
                                            is_selected,
                                            pal,
                                            av_tex.as_ref(),
                                        );
                                        if resp.clicked() {
                                            clicked_global = Some(gchat);
                                        }
                                    }
                                }
                            }
                        }

                        if let Some(gchat) = clicked_global {
                            let _ = self.store.upsert_chat(gchat.clone());
                            if !self.chats.iter().any(|c| c.peer_id == gchat.peer_id) {
                                self.chats.push(gchat.clone());
                            }
                            self.chat_search.clear();
                            self.global_search_results.clear();
                            self.global_search_sent_query.clear();
                            clicked_chat = Some(gchat);
                        }
                    });
            });

        if let Some(chat) = clicked_chat {
            self.select_chat(chat);
        }
        if let Some((chat, archived)) = toggle_archive {
            self.set_chat_archived(chat, archived);
        }
        if let Some(chat) = mark_read_chat {
            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                let _ = self.cmd_tx.send(BackendCommand::MarkAsRead { chat });
            } else {
                let _ = self.store.clear_unread(chat.peer_id);
                self.refresh_local_state();
            }
        }
        if let Some(cid) = export_chat_id {
            self.export_chat(cid);
        }
    }

    fn paint_archive_row(
        &self,
        ui: &mut Ui,
        pal: TgPalette,
        title: &str,
        archived_titles_preview: &str,
        badge_count: usize,
    ) -> egui::Response {
        let row_h = 62.0;
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());
        let bg = if resp.hovered() {
            pal.hover_row
        } else {
            pal.sidebar_bg
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);

        let av_center = pos2(rect.left() + 34.0, rect.center().y);
        ui.painter()
            .circle_filled(av_center, 22.0, Color32::from_rgb(76, 92, 108));
        paint_icon(
            ui.painter(),
            Rect::from_center_size(av_center, Vec2::splat(22.0)),
            Icon::ArchiveBox,
            Color32::WHITE,
        );

        let text_x = rect.left() + 68.0;
        ui.painter().text(
            pos2(text_x, rect.top() + 13.0),
            Align2::LEFT_TOP,
            title,
            FontId::proportional(14.0),
            pal.text_primary,
        );

        let badge_text = if badge_count > 0 {
            badge_count.to_string()
        } else {
            String::new()
        };
        let badge_w = if badge_text.is_empty() {
            0.0
        } else {
            (badge_text.len() as f32 * 7.2 + 14.0).max(22.0)
        };
        let preview_avail = (rect.right() - badge_w - 22.0 - text_x).max(60.0);
        let max_chars = (preview_avail / 6.8).clamp(12.0, 44.0) as usize;
        ui.painter().text(
            pos2(text_x, rect.top() + 35.0),
            Align2::LEFT_TOP,
            truncate_str(archived_titles_preview, max_chars),
            FontId::proportional(12.5),
            pal.text_secondary,
        );

        if !badge_text.is_empty() {
            let badge_rect = Rect::from_min_size(
                pos2(rect.right() - badge_w - 12.0, rect.top() + 32.0),
                Vec2::new(badge_w, 20.0),
            );
            ui.painter()
                .rect_filled(badge_rect, CornerRadius::same(10), pal.unread_muted);
            ui.painter().text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                badge_text,
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        resp
    }

    fn paint_dialog_row(
        &self,
        ui: &mut Ui,
        chat: &ChatSummary,
        selected: bool,
        pal: TgPalette,
        avatar_tex: Option<&egui::TextureHandle>,
    ) -> egui::Response {
        let row_h = 62.0;
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());

        let bg = if selected {
            pal.active_row
        } else if resp.hovered() {
            pal.hover_row
        } else {
            pal.sidebar_bg
        };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);

        let painter = ui.painter();
        let av_center = pos2(rect.left() + 34.0, rect.center().y);
        if chat.kind == ChatKind::SavedMessages {
            painter.circle_filled(av_center, 22.0, Color32::from_rgb(77, 166, 232));
            paint_icon(
                painter,
                Rect::from_center_size(av_center, Vec2::splat(20.0)),
                Icon::Bookmark,
                Color32::WHITE,
            );
        } else if let Some(tex) = avatar_tex.filter(|_| !self.config.streamer_mode) {
            let av_rect = Rect::from_center_size(av_center, Vec2::splat(44.0));
            painter.image(
                tex.id(),
                av_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.circle_filled(av_center, 22.0, avatar_color_for(chat.peer_id));
            painter.text(
                av_center,
                Align2::CENTER_CENTER,
                if self.config.streamer_mode {
                    "••".to_string()
                } else {
                    initials_for(&chat.title)
                },
                FontId::proportional(14.5),
                Color32::WHITE,
            );
        }

        let mut title_x = rect.left() + 68.0;
        let title_color = if selected {
            Color32::WHITE
        } else {
            pal.text_primary
        };
        let sub_color = if selected {
            Color32::from_rgb(208, 226, 245)
        } else {
            pal.text_secondary
        };

        // Mini Group/Channel icon before title (exact Telegram Desktop detail!)
        if matches!(chat.kind, ChatKind::Group | ChatKind::Channel) {
            let icon = if chat.kind == ChatKind::Group {
                Icon::Group
            } else {
                Icon::Megaphone
            };
            paint_icon(
                painter,
                Rect::from_min_size(pos2(title_x, rect.top() + 14.0), Vec2::splat(14.0)),
                icon,
                title_color,
            );
            title_x += 18.0;
        }

        let time_str = format_time_short(chat.last_timestamp);
        let time_right = rect.right() - 12.0;
        painter.text(
            pos2(time_right, rect.top() + 14.0),
            Align2::RIGHT_TOP,
            &time_str,
            FontId::proportional(11.5),
            sub_color,
        );

        // Outgoing double-checkmarks left of timestamp
        if chat.last_is_outgoing && !time_str.is_empty() {
            let check_x = time_right - (time_str.len() as f32 * 6.5) - 18.0;
            paint_icon(
                painter,
                Rect::from_min_size(pos2(check_x, rect.top() + 14.0), Vec2::splat(14.0)),
                Icon::DoubleCheck,
                if selected { Color32::WHITE } else { pal.accent },
            );
        }

        let title_max_chars = ((width - 155.0) / 7.5).clamp(12.0, 34.0) as usize;
        painter.text(
            pos2(title_x, rect.top() + 13.0),
            Align2::LEFT_TOP,
            truncate_str(&chat.title, title_max_chars),
            FontId::proportional(13.8),
            title_color,
        );

        // Second line: red Draft prefix (if unsent draft exists), otherwise optional blue sender prefix + preview
        let mut preview_x = rect.left() + 68.0;
        let active_preview_text: &str;
        if let Some(draft) = chat.draft_text.as_deref().filter(|d| !d.trim().is_empty()) {
            let tr_local = strings(self.config.language);
            let ptxt = format!("{} ", tr_local.draft_prefix);
            let galley = painter.layout_no_wrap(
                ptxt,
                FontId::proportional(12.5),
                if selected {
                    Color32::from_rgb(255, 200, 205)
                } else {
                    Color32::from_rgb(239, 91, 91)
                },
            );
            let pw = galley.size().x;
            painter.galley(pos2(preview_x, rect.top() + 35.0), galley, Color32::WHITE);
            preview_x += pw;
            active_preview_text = draft;
        } else {
            if let Some(prefix) = &chat.last_sender_prefix {
                let ptxt = format!("{prefix}: ");
                let galley = painter.layout_no_wrap(
                    ptxt,
                    FontId::proportional(12.5),
                    if selected { Color32::WHITE } else { pal.accent },
                );
                let pw = galley.size().x;
                painter.galley(pos2(preview_x, rect.top() + 35.0), galley, Color32::WHITE);
                preview_x += pw;
            }
            active_preview_text = &chat.last_message_preview;
        }

        let preview_avail = (rect.right() - 56.0 - preview_x).max(40.0);
        let preview_max = (preview_avail / 6.8).clamp(8.0, 42.0) as usize;
        let masked_preview = if self.config.streamer_mode && !selected {
            "•••••••••••• (Streamer Mode)".to_string()
        } else {
            truncate_str(active_preview_text, preview_max)
        };
        painter.text(
            pos2(preview_x, rect.top() + 35.0),
            Align2::LEFT_TOP,
            masked_preview,
            FontId::proportional(12.5),
            sub_color,
        );

        // Right bottom: unread count pill OR pin icon
        if chat.unread_count > 0 {
            let badge_txt = chat.unread_count.to_string();
            let bw = (badge_txt.len() as f32 * 7.2 + 12.0).max(20.0);
            let br = Rect::from_min_size(
                pos2(rect.right() - bw - 12.0, rect.top() + 33.0),
                Vec2::new(bw, 19.0),
            );
            let bcol = if selected {
                Color32::WHITE
            } else if chat.kind == ChatKind::User && !chat.is_archived() {
                pal.unread_active
            } else {
                pal.unread_muted
            };
            let tcol = if selected {
                pal.active_row
            } else {
                Color32::WHITE
            };
            painter.rect_filled(br, CornerRadius::same(10), bcol);
            painter.text(
                br.center(),
                Align2::CENTER_CENTER,
                badge_txt,
                FontId::proportional(11.0),
                tcol,
            );
        } else if chat.pinned {
            paint_icon(
                painter,
                Rect::from_min_size(
                    pos2(rect.right() - 26.0, rect.top() + 36.0),
                    Vec2::splat(13.0),
                ),
                Icon::Pin,
                sub_color,
            );
        }

        // Subtle red dot indicator on avatar corner if chat holds Anti-Delete preserved messages
        if chat.deleted_count > 0 {
            painter.circle_filled(
                pos2(av_center.x + 16.0, av_center.y + 16.0),
                5.0,
                Color32::from_rgb(220, 62, 88),
            );
        }

        resp
    }

    // ─── Screenshot 1: Right Chat Canvas (Empty Pill or Active Chat View) ───────

    fn render_main_pane(&mut self, ui: &mut Ui) {
        let pal = self.palette();
        let tr = strings(self.config.language);

        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.chat_canvas).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                let Some(active_chat) = self.selected_chat() else {
                    // Authentic Telegram Desktop empty state pill centered in #0E1621 canvas!
                    let avail = ui.available_rect_before_wrap();
                    let pill_galley = ui.painter().layout_no_wrap(
                        tr.select_chat_prompt.to_string(),
                        FontId::proportional(13.5),
                        pal.text_primary,
                    );
                    let pill_size = pill_galley.size() + Vec2::new(28.0, 14.0);
                    let pill_rect = Rect::from_center_size(avail.center(), pill_size);
                    ui.painter()
                        .rect_filled(pill_rect, CornerRadius::same(14), pal.empty_pill);
                    ui.painter().galley(
                        pill_rect.center() - pill_galley.size() * 0.5,
                        pill_galley,
                        pal.text_primary,
                    );
                    return;
                };

                // Slim Telegram chat header (#17212B)
                egui::Panel::top("tg_chat_header")
                    .show_separator_line(false)
                    .frame(
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .inner_margin(Margin::symmetric(16, 9))
                            .stroke(Stroke::new(1.0, pal.hairline)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new(&active_chat.title)
                                        .size(14.5)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                // Check live incoming typing indicator (auto-expires after 6s)
                                let now_f = now_unix() as f64;
                                let typing_text = self
                                    .typing_indicators
                                    .get(&active_chat.peer_id)
                                    .and_then(|(who, act, exp)| {
                                        if *exp > now_f {
                                            if who.is_empty() {
                                                Some(act.clone())
                                            } else {
                                                Some(format!("{who} is {act}"))
                                            }
                                        } else {
                                            None
                                        }
                                    });
                                let chat_ghost_on = self
                                    .config
                                    .ghost
                                    .is_ghost_active_for(active_chat.peer_id);
                                let base_sub = if let Some(ref typing) = typing_text {
                                    typing.clone()
                                } else {
                                    match (active_chat.kind, active_chat.member_count) {
                                        (ChatKind::Group, Some(n)) => {
                                            format!("{n} {}", tr.members_suffix)
                                        }
                                        (ChatKind::Channel, Some(n)) => {
                                            format!("{n} {}", tr.subscribers_suffix)
                                        }
                                        _ if chat_ghost_on => tr.ghost_offline.to_string(),
                                        _ => tr.online.to_string(),
                                    }
                                };
                                let sub = if typing_text.is_some() {
                                    base_sub
                                } else if active_chat.deleted_count > 0
                                    || active_chat.edited_count > 0
                                {
                                    format!(
                                        "{base_sub} · {} {} · {} {}",
                                        active_chat.deleted_count,
                                        tr.deleted_word,
                                        active_chat.edited_count,
                                        tr.edited_word
                                    )
                                } else {
                                    base_sub
                                };
                                ui.label(
                                    RichText::new(sub)
                                        .size(12.0)
                                        .color(
                                            if typing_text.is_some()
                                                || (active_chat.kind == ChatKind::User
                                                    && chat_ghost_on)
                                            {
                                                pal.accent
                                            } else {
                                                pal.text_secondary
                                            },
                                        ),
                                );
                            });

                            // AyuGram / Telegram Desktop sleek header toolbar (right-to-left: ⋮, ◫ Info, ✓✓ Read, 📋 Deleted, 🛡️ Ghost, 🔍 Search)
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;

                                // ⋮ Chat Actions Dropdown Menu (Archive/Unarchive, Export JSON, Forensic Feed, Info)
                                let menu_btn = icon_button(
                                    ui,
                                    Icon::DotsVertical,
                                    32.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                );
                                let popup_id = ui.make_persistent_id(("tg_chat_more_menu", active_chat.peer_id));
                                if menu_btn.clicked() {
                                    egui::Popup::toggle_id(ui.ctx(), popup_id);
                                }
                                egui::Popup::menu(&menu_btn)
                                    .id(popup_id)
                                    .show(|ui| {
                                        ui.set_min_width(185.0);
                                        let arch_lbl = if active_chat.is_archived() {
                                            tr.unarchive_chat
                                        } else {
                                            tr.archive_chat
                                        };
                                        if ui.button(arch_lbl).clicked() {
                                            self.set_chat_archived(
                                                active_chat.clone(),
                                                !active_chat.is_archived(),
                                            );
                                            ui.close();
                                        }
                                        if ui.button(tr.export_archive).clicked() {
                                            self.export_chat(active_chat.peer_id);
                                            ui.close();
                                        }
                                        if ui.button(tr.forensic_feed).clicked() {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ForensicFeed);
                                            ui.close();
                                        }
                                        if ui.button(tr.chat_info).clicked() {
                                            self.chat_info_open = !self.chat_info_open;
                                            if self.chat_info_open {
                                                if matches!(
                                                    self.auth_stage,
                                                    AuthStage::Authorized { .. }
                                                ) {
                                                    let _ = self.cmd_tx.send(
                                                        BackendCommand::LoadChatInfo {
                                                            chat: active_chat.clone(),
                                                        },
                                                    );
                                                } else {
                                                    self.chat_info_cache.insert(
                                                        active_chat.peer_id,
                                                        demo_chat_info(&active_chat),
                                                    );
                                                }
                                            }
                                            ui.close();
                                        }
                                    });

                                // ◫ Right-Side Chat Info & Shared Media Panel toggle (exact Telegram Desktop icon!)
                                if icon_button(
                                    ui,
                                    Icon::SidebarRight,
                                    32.0,
                                    if self.chat_info_open {
                                        pal.accent
                                    } else {
                                        pal.icon_muted
                                    },
                                    pal.text_primary,
                                )
                                .on_hover_text(tr.chat_info)
                                .clicked()
                                {
                                    self.chat_info_open = !self.chat_info_open;
                                    if self.chat_info_open {
                                        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                            let _ = self.cmd_tx.send(BackendCommand::LoadChatInfo {
                                                chat: active_chat.clone(),
                                            });
                                        } else {
                                            self.chat_info_cache.insert(
                                                active_chat.peer_id,
                                                demo_chat_info(&active_chat),
                                            );
                                        }
                                    }
                                }

                                // 📋 Deleted / Anti-Delete History filter button (clean AyuGram clipboard icon!)
                                let del_color = if self.show_deleted_only {
                                    Color32::from_rgb(239, 91, 91)
                                } else {
                                    pal.icon_muted
                                };
                                if icon_button(
                                    ui,
                                    Icon::ClipboardHistory,
                                    32.0,
                                    del_color,
                                    Color32::from_rgb(239, 91, 91),
                                )
                                .on_hover_text(tr.deleted_only)
                                .clicked()
                                {
                                    self.show_deleted_only = !self.show_deleted_only;
                                }

                                // 🛡️ Per-chat Ghost Mode shield toggle (exact AyuGram shield-star icon!)
                                if self.config.ghost.ghost_mode {
                                    let ghost_for_chat = self
                                        .config
                                        .ghost
                                        .is_ghost_active_for(active_chat.peer_id);
                                    let g_tip = if ghost_for_chat {
                                        "Ghost Mode ACTIVE for this chat"
                                    } else {
                                        "Ghost Mode BYPASSED for this chat"
                                    };
                                    if icon_button(
                                        ui,
                                        Icon::ShieldStar,
                                        32.0,
                                        if ghost_for_chat {
                                            pal.accent
                                        } else {
                                            Color32::from_rgb(245, 185, 66)
                                        },
                                        pal.text_primary,
                                    )
                                    .on_hover_text(g_tip)
                                    .clicked()
                                    {
                                        if ghost_for_chat {
                                            self.config
                                                .ghost
                                                .per_chat_ghost_disabled
                                                .insert(active_chat.peer_id);
                                            self.show_toast(
                                                format!(
                                                    "Ghost Mode bypassed for '{}'.",
                                                    active_chat.title
                                                ),
                                                false,
                                            );
                                        } else {
                                            self.config
                                                .ghost
                                                .per_chat_ghost_disabled
                                                .remove(&active_chat.peer_id);
                                            self.show_toast(
                                                format!(
                                                    "Ghost Mode active for '{}'.",
                                                    active_chat.title
                                                ),
                                                false,
                                            );
                                        }
                                        let ctx_c = ui.ctx().clone();
                                        self.persist_config(&ctx_c);
                                    }
                                }

                                // ✓✓ Manual mark-read button when Ghost Mode suppresses read receipts
                                if self.config.ghost.suppress_read_receipts_for(active_chat.peer_id)
                                {
                                    if icon_button(
                                        ui,
                                        Icon::DoubleCheck,
                                        32.0,
                                        pal.icon_muted,
                                        pal.accent,
                                    )
                                    .on_hover_text(tr.send_read_receipt)
                                    .clicked()
                                    {
                                        if matches!(
                                            self.auth_stage,
                                            AuthStage::Authorized { .. }
                                        ) {
                                            let _ = self.cmd_tx.send(BackendCommand::MarkAsRead {
                                                chat: active_chat.clone(),
                                            });
                                        } else {
                                            let _ = self.store.clear_unread(active_chat.peer_id);
                                            self.refresh_local_state();
                                        }
                                    }
                                }

                                // 🔍 In-chat Search button
                                if icon_button(
                                    ui,
                                    Icon::Search,
                                    32.0,
                                    if self.show_chat_search_bar {
                                        pal.accent
                                    } else {
                                        pal.icon_muted
                                    },
                                    pal.text_primary,
                                )
                                .on_hover_text(tr.search)
                                .clicked()
                                {
                                    self.show_chat_search_bar = !self.show_chat_search_bar;
                                }

                                if self.show_chat_search_bar {
                                    Frame::new()
                                        .fill(pal.search_fill)
                                        .corner_radius(CornerRadius::same(12))
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.add(
                                                TextEdit::singleline(&mut self.message_search)
                                                    .frame(Frame::NONE)
                                                    .hint_text(tr.search)
                                                    .desired_width(140.0),
                                            );
                                        });
                                }
                            });
                        });

                        // Subtle sandbox testing strip when not signed in yet
                        if self.auth_stage == AuthStage::DemoMode {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Sandbox:")
                                        .size(11.0)
                                        .color(pal.text_secondary),
                                );
                                if ui.small_button("+ Incoming").clicked() {
                                    self.demo_simulate_incoming();
                                }
                                if ui.small_button("Edit Last").clicked() {
                                    self.demo_simulate_edit_last();
                                }
                                if ui.small_button("Delete Last (Anti-Delete)").clicked() {
                                    self.demo_simulate_delete_last();
                                }
                                if ui.small_button(tr.connect_telegram).clicked() {
                                    self.open_auth_modal();
                                }
                            });
                        }
                    });

                // Multi-Select Action Bar (Forward / Forward No-Quote / Copy / Delete / Cancel)
                if !self.selected_msg_ids.is_empty() {
                    let count = self.selected_msg_ids.len();
                    egui::Panel::top("tg_multiselect_bar")
                        .show_separator_line(false)
                        .frame(
                            Frame::new()
                                .fill(pal.active_row)
                                .inner_margin(Margin::symmetric(16, 7)),
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{count} selected"))
                                        .size(13.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.add_space(12.0);
                                if ui.small_button(tr.forward_message).clicked() {
                                    let ids: Vec<i32> =
                                        self.selected_msg_ids.iter().copied().collect();
                                    self.open_forward_picker(active_chat.clone(), ids, false);
                                }
                                if ui.small_button(tr.forward_no_quote).clicked() {
                                    let ids: Vec<i32> =
                                        self.selected_msg_ids.iter().copied().collect();
                                    self.open_forward_picker(active_chat.clone(), ids, true);
                                }
                                if ui.small_button(tr.copy).clicked() {
                                    if let Some(list) =
                                        self.messages_by_chat.get(&active_chat.peer_id)
                                    {
                                        let combined = list
                                            .iter()
                                            .filter(|m| self.selected_msg_ids.contains(&m.msg_id))
                                            .map(|m| format!("{}: {}", m.sender_name, m.text))
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        ui.ctx().copy_text(combined);
                                        self.toast = Some((
                                            format!("Copied {count} selected message(s)."),
                                            false,
                                        ));
                                    }
                                    self.selected_msg_ids.clear();
                                }
                                if ui
                                    .small_button(
                                        RichText::new(tr.delete_message)
                                            .color(Color32::from_rgb(255, 160, 165)),
                                    )
                                    .clicked()
                                {
                                    let ids: Vec<i32> =
                                        self.selected_msg_ids.iter().copied().collect();
                                    for mid in ids {
                                        self.delete_message(active_chat.clone(), mid);
                                    }
                                    self.selected_msg_ids.clear();
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button(tr.cancel_btn).clicked() {
                                        self.selected_msg_ids.clear();
                                    }
                                });
                            });
                        });
                }

                // Screenshot 1: Clickable Pinned Message Banner directly beneath the chat header!
                if let Some(pinned_text) = active_chat.pinned_message.as_deref() {
                    let pin_target_id = active_chat.pinned_message_id;
                    let mut jump_to_pinned = false;
                    egui::Panel::top("tg_pinned_banner")
                        .show_separator_line(false)
                        .frame(
                            Frame::new()
                                .fill(pal.sidebar_bg)
                                .inner_margin(Margin::symmetric(16, 6))
                                .stroke(Stroke::new(1.0, pal.hairline)),
                        )
                        .show(ui, |ui| {
                            let row_resp = ui
                                .horizontal(|ui| {
                                    // Vertical #5EB5F7 accent bar
                                    let (bar_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(2.5, 30.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        bar_rect,
                                        CornerRadius::same(1),
                                        pal.accent,
                                    );
                                    ui.add_space(8.0);
                                    let avail_chars = ((ui.available_width() - 48.0) / 6.7)
                                        .clamp(24.0, 120.0)
                                        as usize;
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(
                                            RichText::new(tr.pinned_message)
                                                .size(11.8)
                                                .strong()
                                                .color(pal.accent),
                                        );
                                        ui.label(
                                            RichText::new(truncate_str(pinned_text, avail_chars))
                                                .size(12.2)
                                                .color(pal.text_primary),
                                        );
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (pr, _) = ui.allocate_exact_size(
                                            Vec2::splat(16.0),
                                            Sense::hover(),
                                        );
                                        paint_icon(ui.painter(), pr, Icon::Pin, pal.icon_muted);
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if row_resp
                                .on_hover_text("Click to jump to pinned message")
                                .clicked()
                            {
                                jump_to_pinned = true;
                            }
                        });
                    if jump_to_pinned {
                        if let Some(pid) = pin_target_id {
                            let now_sec = ui.input(|i| i.time);
                            self.jump_to_message(active_chat.peer_id, pid, now_sec);
                        }
                    }
                }

                // Forum Topics chip strip for Telegram Forum Supergroups
                if let Some(topics) = self.forum_topics.get(&active_chat.peer_id).cloned() {
                    if !topics.is_empty() {
                        egui::Panel::top("tg_forum_topics_bar")
                            .show_separator_line(false)
                            .frame(
                                Frame::new()
                                    .fill(pal.sidebar_bg)
                                    .inner_margin(Margin::symmetric(14, 6))
                                    .stroke(Stroke::new(1.0, pal.hairline)),
                            )
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                                    let all_active = self.selected_topic_id.is_none();
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr.all_topics).size(11.5).color(
                                                    if all_active {
                                                        Color32::WHITE
                                                    } else {
                                                        pal.text_secondary
                                                    },
                                                ),
                                            )
                                            .fill(if all_active {
                                                pal.switch_on
                                            } else {
                                                pal.search_fill
                                            })
                                            .corner_radius(CornerRadius::same(10)),
                                        )
                                        .clicked()
                                    {
                                        self.selected_topic_id = None;
                                    }
                                    for t in topics {
                                        let active = self.selected_topic_id == Some(t.id);
                                        let lbl = if t.unread_count > 0 {
                                            format!("{} ({})", t.title, t.unread_count)
                                        } else {
                                            t.title.clone()
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(lbl).size(11.5).color(
                                                        if active {
                                                            Color32::WHITE
                                                        } else {
                                                            pal.text_primary
                                                        },
                                                    ),
                                                )
                                                .fill(if active {
                                                    pal.switch_on
                                                } else {
                                                    pal.search_fill
                                                })
                                                .corner_radius(CornerRadius::same(10)),
                                            )
                                            .clicked()
                                        {
                                            self.selected_topic_id = Some(t.id);
                                        }
                                    }
                                });
                            });
                    }
                }

                // Right-Side Collapsible Chat Info & Shared Media Panel
                let mut info_jump_msg_id: Option<i32> = None;
                let mut info_open_lightbox: Option<(String, String)> = None;
                let mut info_open_file: Option<String> = None;
                let mut info_open_url: Option<String> = None;
                if self.chat_info_open {
                    let chat_msgs_snap = self
                        .messages_by_chat
                        .get(&active_chat.peer_id)
                        .cloned()
                        .unwrap_or_default();
                    let info_data = self
                        .chat_info_cache
                        .get(&active_chat.peer_id)
                        .cloned()
                        .unwrap_or_else(|| demo_chat_info(&active_chat));
                    let ctx_c = ui.ctx().clone();
                    let av_tex = active_chat
                        .avatar_path
                        .as_deref()
                        .and_then(|p| self.get_or_load_avatar_texture(&ctx_c, p));

                    egui::Panel::right("tg_chat_info_panel")
                        .resizable(false)
                        .exact_size(292.0)
                        .show_separator_line(false)
                        .frame(
                            Frame::new()
                                .fill(pal.sidebar_bg)
                                .inner_margin(Margin::ZERO)
                                .stroke(Stroke::new(1.0, pal.hairline)),
                        )
                        .show(ui, |ui| {
                            Frame::new()
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(tr.chat_info)
                                                .size(14.5)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if icon_button(
                                                    ui,
                                                    Icon::Close,
                                                    22.0,
                                                    pal.icon_muted,
                                                    pal.text_primary,
                                                )
                                                .clicked()
                                                {
                                                    self.chat_info_open = false;
                                                }
                                            },
                                        );
                                    });
                                });

                            ScrollArea::vertical()
                                .id_salt(("tg_chat_info_scroll", active_chat.peer_id))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(16, 10))
                                        .show(ui, |ui| {
                                            ui.vertical_centered(|ui| {
                                                let (av_r, _) = ui.allocate_exact_size(
                                                    Vec2::splat(72.0),
                                                    Sense::hover(),
                                                );
                                                if let Some(tex) = av_tex.as_ref().filter(|_| !self.config.streamer_mode) {
                                                    ui.painter().image(
                                                        tex.id(),
                                                        av_r,
                                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                                        Color32::WHITE,
                                                    );
                                                } else {
                                                    ui.painter().circle_filled(
                                                        av_r.center(),
                                                        36.0,
                                                        avatar_color_for(active_chat.peer_id),
                                                    );
                                                    ui.painter().text(
                                                        av_r.center(),
                                                        Align2::CENTER_CENTER,
                                                        initials_for(&active_chat.title),
                                                        FontId::proportional(22.0),
                                                        Color32::WHITE,
                                                    );
                                                }
                                                ui.add_space(8.0);
                                                ui.label(
                                                    RichText::new(&active_chat.title)
                                                        .size(15.0)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                if let Some(u) = &active_chat.username {
                                                    let handle = if self.config.streamer_mode {
                                                        "@••••••••".to_string()
                                                    } else {
                                                        format!("@{u}")
                                                    };
                                                    ui.label(
                                                        RichText::new(handle)
                                                            .size(12.2)
                                                            .color(pal.accent),
                                                    );
                                                }
                                                let meta = match (
                                                    active_chat.member_count,
                                                    info_data.online_count,
                                                ) {
                                                    (Some(m), Some(on)) => {
                                                        format!("{m} members · {on} online")
                                                    }
                                                    (Some(m), None) => format!("{m} members"),
                                                    _ => format!("Peer ID: {}", active_chat.peer_id),
                                                };
                                                ui.label(
                                                    RichText::new(meta)
                                                        .size(11.5)
                                                        .color(pal.text_secondary),
                                                );
                                            });

                                            if !info_data.about.is_empty() {
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new(tr.bio_label)
                                                        .size(11.0)
                                                        .color(pal.accent),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&info_data.about)
                                                            .size(12.2)
                                                            .color(pal.text_primary),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        });

                                    recessed_band(ui, 292.0, 6.0, pal.recessed_band);

                                    // Shared Media Tabs: Photos | Files | Links | Deleted | Members
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                                let mut tabs = vec![
                                                    (ChatInfoTab::Photos, tr.tab_photos),
                                                    (ChatInfoTab::Files, tr.tab_files),
                                                    (ChatInfoTab::Links, tr.tab_links),
                                                    (ChatInfoTab::Deleted, tr.tab_deleted),
                                                ];
                                                if !info_data.members.is_empty() {
                                                    tabs.push((ChatInfoTab::Members, tr.tab_members));
                                                }
                                                for (tab, lbl) in tabs {
                                                    let active = self.chat_info_tab == tab;
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(lbl)
                                                                    .size(11.2)
                                                                    .color(if active {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        pal.text_secondary
                                                                    }),
                                                            )
                                                            .fill(if active {
                                                                pal.switch_on
                                                            } else {
                                                                pal.search_fill
                                                            })
                                                            .corner_radius(CornerRadius::same(8)),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.chat_info_tab = tab;
                                                    }
                                                }
                                            });
                                            ui.add_space(8.0);

                                            match self.chat_info_tab {
                                                ChatInfoTab::Photos => {
                                                    let photos: Vec<(String, String)> = chat_msgs_snap
                                                        .iter()
                                                        .filter(|m| m.attachment_is_image)
                                                        .filter_map(|m| {
                                                            m.attachment_path
                                                                .as_ref()
                                                                .map(|p| (p.clone(), m.text.clone()))
                                                        })
                                                        .collect();
                                                    if photos.is_empty() {
                                                        ui.label(
                                                            RichText::new("No cached photos yet.")
                                                                .size(12.0)
                                                                .color(pal.text_secondary),
                                                        );
                                                    } else {
                                                        for chunk in photos.chunks(2) {
                                                            ui.horizontal(|ui| {
                                                                for (p, cap) in chunk {
                                                                    if let Some(tex) = self
                                                                        .get_or_load_image_texture(
                                                                            &ctx_c, p,
                                                                        )
                                                                    {
                                                                        let r = ui.add(
                                                                            egui::Image::from_texture(&tex)
                                                                                .fit_to_exact_size(Vec2::new(124.0, 94.0))
                                                                                .corner_radius(CornerRadius::same(6))
                                                                                .sense(Sense::click()),
                                                                        );
                                                                        if r.clicked() {
                                                                            info_open_lightbox =
                                                                                Some((p.clone(), cap.clone()));
                                                                        }
                                                                    }
                                                                }
                                                            });
                                                            ui.add_space(4.0);
                                                        }
                                                    }
                                                }
                                                ChatInfoTab::Files => {
                                                    let files: Vec<&StoredMessage> = chat_msgs_snap
                                                        .iter()
                                                        .filter(|m| {
                                                            !m.attachment_is_image
                                                                && (m.attachment_name.is_some()
                                                                    || m.attachment_path.is_some())
                                                        })
                                                        .collect();
                                                    if files.is_empty() {
                                                        ui.label(
                                                            RichText::new("No files in this chat.")
                                                                .size(12.0)
                                                                .color(pal.text_secondary),
                                                        );
                                                    } else {
                                                        for f in files {
                                                            let fname = f
                                                                .attachment_name
                                                                .as_deref()
                                                                .unwrap_or("File");
                                                            let sz = f
                                                                .attachment_size
                                                                .map(format_file_size)
                                                                .unwrap_or_default();
                                                            if ui
                                                                .button(
                                                                    RichText::new(format!(
                                                                        "📄 {} ({sz})",
                                                                        truncate_str(fname, 24)
                                                                    ))
                                                                    .size(11.8),
                                                                )
                                                                .clicked()
                                                            {
                                                                if let Some(p) = &f.attachment_path {
                                                                    info_open_file = Some(p.clone());
                                                                } else {
                                                                    info_jump_msg_id = Some(f.msg_id);
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                ChatInfoTab::Links => {
                                                    let mut links = Vec::new();
                                                    for m in &chat_msgs_snap {
                                                        if let Some(wp) = &m.webpage {
                                                            links.push((
                                                                wp.title
                                                                    .clone()
                                                                    .unwrap_or_else(|| wp.url.clone()),
                                                                wp.url.clone(),
                                                            ));
                                                        } else {
                                                            for (lbl, u) in
                                                                extract_urls(&m.text, &m.entities)
                                                            {
                                                                links.push((lbl, u));
                                                            }
                                                        }
                                                    }
                                                    if links.is_empty() {
                                                        ui.label(
                                                            RichText::new("No shared links yet.")
                                                                .size(12.0)
                                                                .color(pal.text_secondary),
                                                        );
                                                    } else {
                                                        for (lbl, u) in links.into_iter().take(30) {
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(
                                                                        RichText::new(format!(
                                                                            "🔗 {}",
                                                                            truncate_str(&lbl, 30)
                                                                        ))
                                                                        .size(11.8)
                                                                        .color(pal.accent),
                                                                    )
                                                                    .frame(false),
                                                                )
                                                                .clicked()
                                                            {
                                                                info_open_url = Some(u);
                                                            }
                                                        }
                                                    }
                                                }
                                                ChatInfoTab::Deleted => {
                                                    let dels: Vec<&StoredMessage> = chat_msgs_snap
                                                        .iter()
                                                        .filter(|m| m.is_deleted)
                                                        .collect();
                                                    if dels.is_empty() {
                                                        ui.label(
                                                            RichText::new("No deleted messages archived in this chat.")
                                                                .size(12.0)
                                                                .color(pal.text_secondary),
                                                        );
                                                    } else {
                                                        for d in dels {
                                                            Frame::new()
                                                                .fill(pal.bubble_deleted)
                                                                .corner_radius(CornerRadius::same(7))
                                                                .inner_margin(Margin::symmetric(8, 6))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        ui.label(
                                                                            RichText::new(&d.sender_name)
                                                                                .size(11.5)
                                                                                .strong()
                                                                                .color(Color32::from_rgb(245, 98, 114)),
                                                                        );
                                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                            if ui.small_button("Jump").clicked() {
                                                                                info_jump_msg_id = Some(d.msg_id);
                                                                            }
                                                                        });
                                                                    });
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(truncate_str(&d.text, 100))
                                                                                .size(11.5)
                                                                                .color(pal.text_primary),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                });
                                                            ui.add_space(4.0);
                                                        }
                                                    }
                                                }
                                                ChatInfoTab::Members => {
                                                    for m in &info_data.members {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(&m.name)
                                                                    .size(12.2)
                                                                    .strong()
                                                                    .color(pal.text_primary),
                                                            );
                                                            if m.is_admin {
                                                                ui.label(
                                                                    RichText::new("admin")
                                                                        .size(10.5)
                                                                        .color(pal.accent),
                                                                );
                                                            }
                                                        });
                                                        ui.label(
                                                            RichText::new(&m.status)
                                                                .size(10.8)
                                                                .color(pal.text_secondary),
                                                        );
                                                        ui.add_space(4.0);
                                                    }
                                                }
                                            }
                                        });
                                });
                        });
                }
                if let Some(mid) = info_jump_msg_id {
                    let now_sec = ui.input(|i| i.time);
                    self.jump_to_message(active_chat.peer_id, mid, now_sec);
                }
                if let Some((p, cap)) = info_open_lightbox {
                    self.lightbox_zoom = 1.0;
                    self.lightbox_image = Some((p, cap));
                }
                if let Some(p) = info_open_file {
                    self.open_file_safe(std::path::Path::new(&p));
                }
                if let Some(u) = info_open_url {
                    self.open_url_safe(ui.ctx(), &u);
                }

                // Handle Drag & Drop files onto the active chat window
                let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .map(|f| f.path().to_path_buf())
                        .collect()
                });
                if !dropped.is_empty() {
                    self.queue_attachment_paths(dropped);
                }
                let hovering_files = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());

                // Slim Telegram bottom message composer (#17212B)
                egui::Panel::bottom("tg_composer")
                    .show_separator_line(false)
                    .frame(
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .inner_margin(Margin::symmetric(14, 10))
                            .stroke(Stroke::new(1.0, pal.hairline)),
                    )
                    .show(ui, |ui| {
                        // Active file upload progress bar
                        if let Some(tp) = self.active_transfers.get(&(active_chat.peer_id, 0)).cloned() {
                            let frac = (tp.transferred as f32 / tp.total.max(1) as f32).clamp(0.0, 1.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "⬆ Uploading {} ({} / {})",
                                        truncate_str(&tp.file_name, 26),
                                        format_file_size(tp.transferred),
                                        format_file_size(tp.total)
                                    ))
                                    .size(11.5)
                                    .color(pal.accent),
                                );
                            });
                            ui.add(egui::ProgressBar::new(frac).show_percentage());
                            ui.add_space(5.0);
                        }

                        // Editing message bar
                        if let Some((eid, orig_snippet)) = self.editing_msg.clone() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("✎ Editing #{eid}: {orig_snippet}"))
                                        .size(11.5)
                                        .color(Color32::from_rgb(245, 185, 66)),
                                );
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    18.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.editing_msg = None;
                                    self.composer_text.clear();
                                }
                            });
                            ui.add_space(4.0);
                        } else if let Some((rid, snippet)) = self.reply_to_msg.clone() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("↳ #{rid}: {snippet}"))
                                        .size(11.5)
                                        .color(pal.accent),
                                );
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    18.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.reply_to_msg = None;
                                }
                            });
                            ui.add_space(4.0);
                        }

                        // Pending file / photo attachments preview strip
                        if !self.pending_attachments.is_empty() {
                            let mut remove_idx: Option<usize> = None;
                            let mut toggle_photo_idx: Option<usize> = None;
                            let att_snapshot = self.pending_attachments.clone();
                            let ctx_for_att = ui.ctx().clone();

                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for (idx, att) in att_snapshot.iter().enumerate() {
                                    Frame::new()
                                        .fill(pal.search_fill)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(8, 5))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                if att.is_image {
                                                    let p_str =
                                                        att.path.to_string_lossy().into_owned();
                                                    if let Some(tex) = self
                                                        .get_or_load_image_texture(
                                                            &ctx_for_att,
                                                            &p_str,
                                                        )
                                                    {
                                                        ui.add(
                                                            egui::Image::from_texture(&tex)
                                                                .fit_to_exact_size(Vec2::splat(
                                                                    28.0,
                                                                ))
                                                                .corner_radius(CornerRadius::same(
                                                                    4,
                                                                )),
                                                        );
                                                    }
                                                } else {
                                                    let (dr, _) = ui.allocate_exact_size(
                                                        Vec2::splat(20.0),
                                                        Sense::hover(),
                                                    );
                                                    paint_icon(
                                                        ui.painter(),
                                                        dr,
                                                        Icon::Document,
                                                        pal.accent,
                                                    );
                                                }

                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 0.0;
                                                    ui.label(
                                                        RichText::new(truncate_str(&att.name, 22))
                                                            .size(11.5)
                                                            .color(pal.text_primary),
                                                    );
                                                    ui.label(
                                                        RichText::new(format_file_size(att.size))
                                                            .size(10.0)
                                                            .color(pal.text_secondary),
                                                    );
                                                });

                                                if att.is_image {
                                                    let mode = if att.send_as_photo {
                                                        "Photo"
                                                    } else {
                                                        "File"
                                                    };
                                                    if ui
                                                        .small_button(
                                                            RichText::new(mode)
                                                                .size(10.0)
                                                                .color(pal.accent),
                                                        )
                                                        .clicked()
                                                    {
                                                        toggle_photo_idx = Some(idx);
                                                    }
                                                }

                                                if icon_button(
                                                    ui,
                                                    Icon::Close,
                                                    16.0,
                                                    pal.icon_muted,
                                                    Color32::from_rgb(239, 91, 91),
                                                )
                                                .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            });
                                        });
                                }
                            });
                            if let Some(i) = toggle_photo_idx {
                                if let Some(a) = self.pending_attachments.get_mut(i) {
                                    a.send_as_photo = !a.send_as_photo;
                                }
                            }
                            if let Some(i) = remove_idx {
                                self.pending_attachments.remove(i);
                            }
                            ui.add_space(6.0);
                        }

                        // Inline Emoji Picker Drawer (above composer input when open)
                        if self.emoji_picker_open {
                            const EMOJIS: [&str; 24] = [
                                "😀", "😂", "❤️", "🔥", "👍", "🙏", "🎉", "🚀",
                                "😎", "🤔", "😢", "😡", "👀", "💯", "✨", "⚡",
                                "🦀", "💻", "📎", "🔒", "👻", "✅", "❌", "🤝",
                            ];
                            Frame::new()
                                .fill(pal.info_band)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                        for e in EMOJIS {
                                            if ui
                                                .add(
                                                    egui::Button::new(RichText::new(e).size(16.0))
                                                        .frame(false),
                                                )
                                                .clicked()
                                            {
                                                self.composer_text.push_str(e);
                                            }
                                        }
                                    });
                                });
                            ui.add_space(6.0);
                        }

                        ui.horizontal(|ui| {
                            if icon_button(
                                ui,
                                Icon::Paperclip,
                                28.0,
                                if !self.pending_attachments.is_empty() {
                                    pal.accent
                                } else {
                                    pal.icon_muted
                                },
                                pal.text_primary,
                            )
                            .on_hover_text(tr.attach_files)
                            .clicked()
                            {
                                self.pick_attachments();
                            }
                            ui.add_space(4.0);
                            let hint = if self.editing_msg.is_some() {
                                "Edit message..."
                            } else if !self.pending_attachments.is_empty() {
                                "Add a caption..."
                            } else if self
                                .config
                                .ghost
                                .suppress_typing_for(active_chat.peer_id)
                            {
                                tr.write_message_ghost
                            } else {
                                tr.message_placeholder
                            };
                            let input_w = (ui.available_width() - 72.0).max(120.0);
                            let composer_id = Id::unique("tg_composer_input");
                            let composer_focused = ui.ctx().memory(|m| m.has_focus(composer_id));
                            let mut enter_to_send = false;
                            let mut up_quick_edit = false;
                            if composer_focused {
                                ui.ctx().input_mut(|i| {
                                    if i.consume_key(Modifiers::NONE, Key::Enter) {
                                        enter_to_send = true;
                                    }
                                    if self.composer_text.is_empty()
                                        && self.editing_msg.is_none()
                                        && i.consume_key(Modifiers::NONE, Key::ArrowUp)
                                    {
                                        up_quick_edit = true;
                                    }
                                });
                            }
                            if up_quick_edit {
                                if let Some(last_out) = self
                                    .messages_by_chat
                                    .get(&active_chat.peer_id)
                                    .and_then(|ms| {
                                        ms.iter().rev().find(|m| {
                                            m.is_outgoing
                                                && !m.is_deleted
                                                && !m.text.trim().is_empty()
                                        })
                                    })
                                    .cloned()
                                {
                                    self.reply_to_msg = None;
                                    self.editing_msg = Some((
                                        last_out.msg_id,
                                        truncate_str(&last_out.text, 44),
                                    ));
                                    self.composer_text = last_out.text;
                                }
                            }
                            let resp = ScrollArea::vertical()
                                .id_salt("tg_composer_scroll")
                                .max_height(112.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::multiline(&mut self.composer_text)
                                            .id(composer_id)
                                            .desired_rows(1)
                                            .frame(Frame::NONE)
                                            .hint_text(
                                                RichText::new(hint).color(pal.text_secondary),
                                            )
                                            .desired_width(input_w),
                                    )
                                })
                                .inner;
                            if resp.changed() && self.editing_msg.is_none() {
                                let draft_opt = if self.composer_text.trim().is_empty() {
                                    None
                                } else {
                                    Some(self.composer_text.clone())
                                };
                                let _ = self
                                    .store
                                    .set_chat_draft(active_chat.peer_id, draft_opt.clone());
                                if let Some(c) =
                                    self.chats.iter_mut().find(|c| c.peer_id == active_chat.peer_id)
                                {
                                    c.draft_text = draft_opt;
                                }
                            }
                            if icon_button(
                                ui,
                                Icon::Emoji,
                                26.0,
                                if self.emoji_picker_open {
                                    pal.accent
                                } else {
                                    pal.icon_muted
                                },
                                pal.text_primary,
                            )
                            .clicked()
                            {
                                self.emoji_picker_open = !self.emoji_picker_open;
                            }
                            if icon_button(ui, Icon::Send, 30.0, pal.accent, pal.text_primary)
                                .clicked()
                                || enter_to_send
                            {
                                self.send_current_message();
                            }
                        });
                    });

                // Messages timeline
                let msgs = self
                    .messages_by_chat
                    .get(&active_chat.peer_id)
                    .cloned()
                    .unwrap_or_default();
                let reply_lookup: HashMap<i32, (String, String)> = msgs
                    .iter()
                    .map(|m| (m.msg_id, (m.sender_name.clone(), m.text.clone())))
                    .collect();
                let mf = self.message_search.trim().to_lowercase();
                let visible: Vec<StoredMessage> = msgs
                    .into_iter()
                    .filter(|m| {
                        let topic_ok = self
                            .selected_topic_id
                            .is_none_or(|tid| m.topic_id == Some(tid) || m.msg_id == tid);
                        topic_ok
                            && (!self.show_deleted_only || m.is_deleted)
                            && (mf.is_empty()
                                || m.text.to_lowercase().contains(&mf)
                                || m.sender_name.to_lowercase().contains(&mf)
                                || m.attachment_name
                                    .as_deref()
                                    .unwrap_or("")
                                    .to_lowercase()
                                    .contains(&mf)
                                || m.edit_history
                                    .iter()
                                    .any(|r| r.previous_text.to_lowercase().contains(&mf)))
                    })
                    .collect();

                let is_group = active_chat.kind == ChatKind::Group;
                let bubble_pad = if self.config.compact_bubbles {
                    Margin::symmetric(9, 5)
                } else {
                    Margin::symmetric(11, 7)
                };
                let show_secs = self.config.show_seconds_in_time;

                let mut pending_delete_id: Option<i32> = None;
                let mut pending_pin: Option<(i32, String)> = None;
                let mut pending_edit: Option<(i32, String)> = None;
                let mut pending_download_id: Option<i32> = None;
                let mut pending_open_path: Option<String> = None;
                let mut pending_lightbox: Option<(String, String)> = None;
                let mut pending_text_view: Option<(String, String)> = None;
                let mut pending_jump_id: Option<i32> = None;
                let mut pending_reaction: Option<(i32, String, bool)> = None;
                let mut pending_poll_vote: Option<(i32, Vec<u8>)> = None;
                let mut pending_forward: Option<(Vec<i32>, bool)> = None;
                let mut pending_load_older = false;
                let mut pending_open_url: Option<String> = None;
                let mut consumed_scroll_target = false;
                let multi_select_active = !self.selected_msg_ids.is_empty();
                let now_ui_sec = ui.input(|i| i.time);
                let active_highlight_id = self.highlight_msg.and_then(|(id, exp)| {
                    if now_ui_sec < exp {
                        Some(id)
                    } else {
                        None
                    }
                });
                if active_highlight_id.is_some() {
                    ui.ctx().request_repaint();
                }

                egui::CentralPanel::default()
                    .frame(
                        Frame::new()
                            .fill(pal.chat_canvas)
                            .inner_margin(Margin::symmetric(16, 10)),
                    )
                    .show(ui, |ui| {
                        let canvas_rect = ui.available_rect_before_wrap();
                        let ctx_for_imgs = ui.ctx().clone();

                        let scroll_out = ScrollArea::vertical()
                            .id_salt(("tg_msgs", active_chat.peer_id))
                            .stick_to_bottom(self.scroll_to_msg_id.is_none())
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let max_w = (ui.available_width() * 0.66).clamp(240.0, 560.0);

                                // Top scroll-up history pagination header
                                if !self.exhausted_older_chats.contains(&active_chat.peer_id)
                                    && !visible.is_empty()
                                {
                                    ui.vertical_centered(|ui| {
                                        if self.loading_older_chat == Some(active_chat.peer_id) {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new("Loading older history...")
                                                        .size(11.5)
                                                        .color(pal.text_secondary),
                                                );
                                            });
                                        } else if ui
                                            .small_button(
                                                RichText::new(format!("↑ {}", tr.load_older))
                                                    .size(11.5)
                                                    .color(pal.accent),
                                            )
                                            .clicked()
                                        {
                                            pending_load_older = true;
                                        }
                                    });
                                    ui.add_space(6.0);
                                }

                                let mut v_idx = 0usize;
                                let mut last_day_key: i64 = 0;
                                while v_idx < visible.len() {
                                    let msg_day = date_day_key(visible[v_idx].timestamp);
                                    if msg_day > 0 && msg_day != last_day_key {
                                        last_day_key = msg_day;
                                        let date_lbl = format_date_divider(
                                            visible[v_idx].timestamp,
                                            self.config.language,
                                        );
                                        if !date_lbl.is_empty() {
                                            let row_w = ui.available_width();
                                            let galley = ui.painter().layout_no_wrap(
                                                date_lbl,
                                                FontId::proportional(11.5),
                                                pal.text_primary,
                                            );
                                            let pill_size = galley.size() + Vec2::new(22.0, 8.0);
                                            let (row_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(row_w, pill_size.y + 12.0),
                                                Sense::hover(),
                                            );
                                            let pill_rect = Rect::from_center_size(
                                                row_rect.center(),
                                                pill_size,
                                            );
                                            ui.painter().rect_filled(
                                                pill_rect,
                                                CornerRadius::same(12),
                                                pal.empty_pill,
                                            );
                                            ui.painter().galley(
                                                pos2(
                                                    pill_rect.center().x - galley.size().x * 0.5,
                                                    pill_rect.center().y - galley.size().y * 0.5,
                                                ),
                                                galley,
                                                pal.text_primary,
                                            );
                                        }
                                    }

                                    // Check for Media Album grouping (2+ consecutive local image messages sharing grouped_id)
                                    if let Some(gid) = visible[v_idx].grouped_id {
                                        if visible[v_idx].attachment_is_image
                                            && visible[v_idx].attachment_path.is_some()
                                        {
                                            let mut end = v_idx + 1;
                                            while end < visible.len()
                                                && visible[end].grouped_id == Some(gid)
                                                && visible[end].attachment_is_image
                                                && visible[end].attachment_path.is_some()
                                            {
                                                end += 1;
                                            }
                                            if end - v_idx >= 2 {
                                                let album_slice = &visible[v_idx..end];
                                                let first = &album_slice[0];
                                                let album_align = if first.is_outgoing {
                                                    Align::Max
                                                } else {
                                                    Align::Min
                                                };
                                                let album_fill = if first.is_outgoing {
                                                    pal.bubble_out
                                                } else {
                                                    pal.bubble_in
                                                };
                                                let mut tex_items: Vec<(String, String, egui::TextureHandle)> =
                                                    Vec::new();
                                                for m in album_slice {
                                                    if let Some(p) = &m.attachment_path {
                                                        if let Some(t) = self
                                                            .get_or_load_image_texture(
                                                                &ctx_for_imgs,
                                                                p,
                                                            )
                                                        {
                                                            tex_items.push((
                                                                p.clone(),
                                                                m.text.clone(),
                                                                t,
                                                            ));
                                                        }
                                                    }
                                                }
                                                ui.with_layout(
                                                    Layout::top_down(album_align),
                                                    |ui| {
                                                        Frame::new()
                                                            .fill(album_fill)
                                                            .corner_radius(CornerRadius::same(12))
                                                            .inner_margin(Margin::same(8))
                                                            .show(ui, |ui| {
                                                                ui.set_max_width(max_w);
                                                                ui.with_layout(
                                                                    Layout::top_down(Align::Min),
                                                                    |ui| {
                                                                        if !first.is_outgoing
                                                                            && is_group
                                                                        {
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    &first.sender_name,
                                                                                )
                                                                                .size(12.5)
                                                                                .strong()
                                                                                .color(
                                                                                    sender_color_for(
                                                                                        &first.sender_name,
                                                                                    ),
                                                                                ),
                                                                            );
                                                                        }
                                                                        let tile_w =
                                                                            ((max_w - 28.0) / 2.0)
                                                                                .clamp(110.0, 210.0);
                                                                        for row_chunk in
                                                                            tex_items.chunks(2)
                                                                        {
                                                                            ui.horizontal(|ui| {
                                                                                ui.spacing_mut()
                                                                                    .item_spacing =
                                                                                    Vec2::splat(4.0);
                                                                                for (p, cap, tex) in
                                                                                    row_chunk
                                                                                {
                                                                                    let img_r = ui.add(
                                                                                        egui::Image::from_texture(tex)
                                                                                            .fit_to_exact_size(Vec2::new(tile_w, 130.0))
                                                                                            .corner_radius(CornerRadius::same(6))
                                                                                            .sense(Sense::click()),
                                                                                    );
                                                                                    if img_r
                                                                                        .on_hover_text("Click to zoom in Lightbox")
                                                                                        .clicked()
                                                                                    {
                                                                                        pending_lightbox = Some((
                                                                                            p.clone(),
                                                                                            cap.clone(),
                                                                                        ));
                                                                                    }
                                                                                }
                                                                            });
                                                                            ui.add_space(4.0);
                                                                        }
                                                                        let caption = album_slice
                                                                            .iter()
                                                                            .find(|m| !m.text.is_empty())
                                                                            .map(|m| m.text.as_str())
                                                                            .unwrap_or("");
                                                                        if !caption.is_empty() {
                                                                            ui.label(
                                                                                RichText::new(caption)
                                                                                    .size(13.2)
                                                                                    .color(pal.text_primary),
                                                                            );
                                                                        }
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "Album ({} photos) · {}",
                                                                                album_slice.len(),
                                                                                format_time_short(first.timestamp)
                                                                            ))
                                                                            .size(10.2)
                                                                            .color(pal.text_secondary),
                                                                        );
                                                                    },
                                                                );
                                                            });
                                                    },
                                                );
                                                ui.add_space(6.0);
                                                v_idx = end;
                                                continue;
                                            }
                                        }
                                    }

                                    let msg = &visible[v_idx];
                                    v_idx += 1;

                                    // Local Regex Ad / Spam Hider (AyuGram-style collapsible filter)
                                    let ad_key = (msg.chat_id, msg.msg_id);
                                    if !msg.is_outgoing
                                        && self.matches_ad_filter(&msg.text)
                                        && !self.revealed_filtered_msgs.contains(&ad_key)
                                    {
                                        ui.horizontal(|ui| {
                                            Frame::new()
                                                .fill(pal.search_fill)
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(10, 5))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "🚫 Hidden by local Ad/Spam filter ({})",
                                                                msg.sender_name
                                                            ))
                                                            .size(11.5)
                                                            .color(pal.text_secondary),
                                                        );
                                                        if ui.small_button("Show").clicked() {
                                                            self.revealed_filtered_msgs
                                                                .insert(ad_key);
                                                        }
                                                    });
                                                });
                                        });
                                        ui.add_space(4.0);
                                        continue;
                                    }

                                    let align = if msg.is_outgoing {
                                        Align::Max
                                    } else {
                                        Align::Min
                                    };
                                    let is_selected_msg =
                                        self.selected_msg_ids.contains(&msg.msg_id);
                                    let is_highlighted =
                                        active_highlight_id == Some(msg.msg_id);
                                    let fill = if is_selected_msg {
                                        Color32::from_rgb(56, 102, 148)
                                    } else if msg.is_deleted {
                                        pal.bubble_deleted
                                    } else if msg.is_outgoing {
                                        pal.bubble_out
                                    } else {
                                        pal.bubble_in
                                    };
                                    let stroke = if is_highlighted {
                                        Stroke::new(2.0, pal.accent)
                                    } else if msg.is_deleted {
                                        Stroke::new(1.0, Color32::from_rgb(218, 72, 92))
                                    } else if is_selected_msg {
                                        Stroke::new(1.5, pal.accent)
                                    } else {
                                        Stroke::NONE
                                    };
                                    let key = (msg.chat_id, msg.msg_id);
                                    let sender_col = sender_color_for(&msg.sender_name);

                                    // Pre-load inline photo texture & text-file preview before entering closure
                                    let inline_tex = if msg.attachment_is_image {
                                        msg.attachment_path.as_deref().and_then(|p| {
                                            self.get_or_load_image_texture(&ctx_for_imgs, p)
                                        })
                                    } else {
                                        None
                                    };
                                    let inline_text_preview = if inline_tex.is_none() {
                                        msg.attachment_path
                                            .as_deref()
                                            .and_then(|p| self.get_or_load_text_preview(p))
                                    } else {
                                        None
                                    };

                                    let mut render_bubble = |ui: &mut Ui| {
                                        let inner_resp = Frame::new()
                                            .fill(fill)
                                            .stroke(stroke)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(bubble_pad)
                                            .show(ui, |ui| {
                                                ui.set_max_width(max_w);
                                                ui.with_layout(
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        // Optional Multi-Select indicator header
                                                        if multi_select_active {
                                                            let mut checked = is_selected_msg;
                                                            if ui
                                                                .checkbox(
                                                                    &mut checked,
                                                                    RichText::new(format!(
                                                                        "#{}",
                                                                        msg.msg_id
                                                                    ))
                                                                    .size(10.5)
                                                                    .color(pal.text_secondary),
                                                                )
                                                                .changed()
                                                            {
                                                                if checked {
                                                                    self.selected_msg_ids
                                                                        .insert(msg.msg_id);
                                                                } else {
                                                                    self.selected_msg_ids
                                                                        .remove(&msg.msg_id);
                                                                }
                                                            }
                                                        }

                                                        // Colored sender name for incoming group messages (Screenshot 1)
                                                        if !msg.is_outgoing && is_group {
                                                            ui.label(
                                                                RichText::new(&msg.sender_name)
                                                                    .size(12.5)
                                                                    .strong()
                                                                    .color(sender_col),
                                                            );
                                                        }

                                                        // Forwarded from attribution header
                                                        if let Some(fwd) = &msg.forwarded_from {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "↪ {} {fwd}",
                                                                    tr.forwarded_from_label
                                                                ))
                                                                .size(11.5)
                                                                .italics()
                                                                .color(pal.accent),
                                                            );
                                                        }

                                                        // Clickable Quoted reply block with vertical #5EB5F7 left bar
                                                        if let Some(reply_id) = msg.reply_to_msg_id {
                                                            let (r_author, r_text) = reply_lookup
                                                                .get(&reply_id)
                                                                .cloned()
                                                                .unwrap_or_else(|| {
                                                                    (
                                                                        format!(
                                                                            "Message #{reply_id}"
                                                                        ),
                                                                        String::new(),
                                                                    )
                                                                });
                                                            let quote_bg = if msg.is_outgoing {
                                                                Color32::from_rgba_unmultiplied(
                                                                    94, 181, 247, 28,
                                                                )
                                                            } else {
                                                                Color32::from_rgba_unmultiplied(
                                                                    94, 181, 247, 20,
                                                                )
                                                            };
                                                            let q_resp = Frame::new()
                                                                .fill(quote_bg)
                                                                .corner_radius(CornerRadius::same(5))
                                                                .inner_margin(Margin::symmetric(8, 4))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        let (bar, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::new(
                                                                                    2.5, 28.0,
                                                                                ),
                                                                                Sense::hover(),
                                                                            );
                                                                        ui.painter().rect_filled(
                                                                            bar,
                                                                            CornerRadius::same(1),
                                                                            pal.accent,
                                                                        );
                                                                        ui.add_space(4.0);
                                                                        ui.vertical(|ui| {
                                                                            ui.spacing_mut()
                                                                                .item_spacing
                                                                                .y = 0.5;
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    r_author,
                                                                                )
                                                                                .size(11.5)
                                                                                .strong()
                                                                                .color(pal.accent),
                                                                            );
                                                                            if !r_text.is_empty() {
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        truncate_str(
                                                                                            &r_text,
                                                                                            54,
                                                                                        ),
                                                                                    )
                                                                                    .size(11.5)
                                                                                    .color(
                                                                                        pal.text_secondary,
                                                                                    ),
                                                                                );
                                                                            }
                                                                        });
                                                                    });
                                                                })
                                                                .response
                                                                .interact(Sense::click());
                                                            if q_resp
                                                                .on_hover_text("Click to jump to replied message")
                                                                .clicked()
                                                            {
                                                                pending_jump_id = Some(reply_id);
                                                            }
                                                            ui.add_space(3.0);
                                                        }

                                                        // Inline Photo Preview (click -> fullscreen Lightbox) OR Inline Text/Code Preview OR Document Card
                                                        if let Some(tex) = &inline_tex {
                                                            let orig = tex.resolution_vec2();
                                                            let scale = (280.0 / orig.x.max(1.0))
                                                                .min(220.0 / orig.y.max(1.0))
                                                                .min(1.0);
                                                            let disp = orig * scale;
                                                            let img_resp = ui.add(
                                                                egui::Image::from_texture(tex)
                                                                    .fit_to_exact_size(disp)
                                                                    .corner_radius(
                                                                        CornerRadius::same(8),
                                                                    )
                                                                    .sense(Sense::click()),
                                                            );
                                                            if img_resp
                                                                .on_hover_text("Click to zoom in Lightbox")
                                                                .clicked()
                                                            {
                                                                if let Some(p) =
                                                                    &msg.attachment_path
                                                                {
                                                                    pending_lightbox = Some((
                                                                        p.clone(),
                                                                        msg.text.clone(),
                                                                    ));
                                                                }
                                                            }
                                                            ui.add_space(4.0);
                                                        } else if let Some((preview_body, total_lines)) =
                                                            &inline_text_preview
                                                        {
                                                            let fname = msg
                                                                .attachment_name
                                                                .as_deref()
                                                                .unwrap_or("file.txt");
                                                            let size_str = msg
                                                                .attachment_size
                                                                .map(format_file_size)
                                                                .unwrap_or_default();
                                                            Frame::new()
                                                                .fill(pal.chat_canvas)
                                                                .stroke(Stroke::new(
                                                                    1.0,
                                                                    pal.search_fill,
                                                                ))
                                                                .corner_radius(CornerRadius::same(8))
                                                                .inner_margin(Margin::symmetric(
                                                                    9, 7,
                                                                ))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        let (dr, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::splat(16.0),
                                                                                Sense::hover(),
                                                                            );
                                                                        paint_icon(
                                                                            ui.painter(),
                                                                            dr,
                                                                            Icon::Document,
                                                                            pal.accent,
                                                                        );
                                                                        ui.label(
                                                                            RichText::new(
                                                                                truncate_str(
                                                                                    fname, 28,
                                                                                ),
                                                                            )
                                                                            .size(12.0)
                                                                            .strong()
                                                                            .color(pal.accent),
                                                                        );
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "{total_lines} lines · {size_str}"
                                                                            ))
                                                                            .size(10.5)
                                                                            .color(
                                                                                pal.text_secondary,
                                                                            ),
                                                                        );
                                                                        if ui
                                                                            .small_button("View")
                                                                            .clicked()
                                                                        {
                                                                            if let Some(p) =
                                                                                &msg.attachment_path
                                                                            {
                                                                                pending_text_view =
                                                                                    Some((
                                                                                        fname.to_string(),
                                                                                        p.clone(),
                                                                                    ));
                                                                            }
                                                                        }
                                                                        if ui
                                                                            .small_button(tr.copy)
                                                                            .clicked()
                                                                        {
                                                                            if let Some(p) =
                                                                                &msg.attachment_path
                                                                            {
                                                                                if let Ok(full) =
                                                                                    std::fs::read_to_string(p)
                                                                                {
                                                                                    ui.ctx()
                                                                                        .copy_text(
                                                                                            full,
                                                                                        );
                                                                                }
                                                                            }
                                                                        }
                                                                    });
                                                                    ui.add_space(4.0);
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(
                                                                                preview_body,
                                                                            )
                                                                            .font(
                                                                                FontId::monospace(
                                                                                    11.3,
                                                                                ),
                                                                            )
                                                                            .color(
                                                                                pal.text_primary,
                                                                            ),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                    if *total_lines > 12 {
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "... ({} more lines — click View)",
                                                                                total_lines - 12
                                                                            ))
                                                                            .size(10.5)
                                                                            .italics()
                                                                            .color(
                                                                                pal.text_secondary,
                                                                            ),
                                                                        );
                                                                    }
                                                                });
                                                            ui.add_space(4.0);
                                                        } else if msg.attachment_name.is_some()
                                                            || msg.attachment_path.is_some()
                                                            || msg.has_remote_media
                                                        {
                                                            let fname = msg
                                                                .attachment_name
                                                                .as_deref()
                                                                .or(msg.media_badge.as_deref())
                                                                .unwrap_or("Attachment");
                                                            let sub_info = match (
                                                                msg.attachment_size,
                                                                msg.attachment_path.is_some(),
                                                                msg.has_remote_media,
                                                            ) {
                                                                (Some(sz), true, _) => format!(
                                                                    "{} · Click to open",
                                                                    format_file_size(sz)
                                                                ),
                                                                (None, true, _) => {
                                                                    "Saved locally · Click to open"
                                                                        .to_string()
                                                                }
                                                                (Some(sz), false, true) => format!(
                                                                    "{} · Click to download",
                                                                    format_file_size(sz)
                                                                ),
                                                                (Some(sz), false, false) => {
                                                                    format_file_size(sz)
                                                                }
                                                                (None, false, true) => {
                                                                    "Telegram media · Click to download"
                                                                        .to_string()
                                                                }
                                                                _ => "Attachment".to_string(),
                                                            };

                                                            let card_bg = if msg.is_outgoing {
                                                                Color32::from_rgba_unmultiplied(
                                                                    255, 255, 255, 18,
                                                                )
                                                            } else {
                                                                pal.search_fill
                                                            };
                                                            let card_resp = Frame::new()
                                                                .fill(card_bg)
                                                                .corner_radius(CornerRadius::same(8))
                                                                .inner_margin(Margin::symmetric(
                                                                    9, 6,
                                                                ))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        let (ic_r, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::splat(34.0),
                                                                                Sense::hover(),
                                                                            );
                                                                        ui.painter().circle_filled(
                                                                            ic_r.center(),
                                                                            16.0,
                                                                            pal.switch_on,
                                                                        );
                                                                        paint_icon(
                                                                            ui.painter(),
                                                                            ic_r.shrink(7.0),
                                                                            if msg.attachment_path
                                                                                .is_some()
                                                                            {
                                                                                Icon::Document
                                                                            } else {
                                                                                Icon::Download
                                                                            },
                                                                            Color32::WHITE,
                                                                        );
                                                                        ui.add_space(4.0);
                                                                        ui.vertical(|ui| {
                                                                            ui.spacing_mut()
                                                                                .item_spacing
                                                                                .y = 1.0;
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    truncate_str(
                                                                                        fname, 34,
                                                                                    ),
                                                                                )
                                                                                .size(12.5)
                                                                                .strong()
                                                                                .color(
                                                                                    pal.text_primary,
                                                                                ),
                                                                            );
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    sub_info,
                                                                                )
                                                                                .size(11.0)
                                                                                .color(
                                                                                    pal.text_secondary,
                                                                                ),
                                                                            );
                                                                        });
                                                                    });
                                                                })
                                                                .response
                                                                .interact(Sense::click());

                                                            if card_resp.clicked() {
                                                                if let Some(p) =
                                                                    &msg.attachment_path
                                                                {
                                                                    pending_open_path =
                                                                        Some(p.clone());
                                                                } else if msg.has_remote_media {
                                                                    pending_download_id =
                                                                        Some(msg.msg_id);
                                                                }
                                                            }
                                                            if let Some(tp) = self
                                                                .active_transfers
                                                                .get(&(msg.chat_id, msg.msg_id))
                                                                .cloned()
                                                            {
                                                                let frac = (tp.transferred as f32
                                                                    / tp.total.max(1) as f32)
                                                                    .clamp(0.0, 1.0);
                                                                ui.add_space(3.0);
                                                                ui.add(
                                                                    egui::ProgressBar::new(frac)
                                                                        .text(format!(
                                                                            "{} / {}",
                                                                            format_file_size(
                                                                                tp.transferred
                                                                            ),
                                                                            format_file_size(
                                                                                tp.total
                                                                            )
                                                                        )),
                                                                );
                                                            }
                                                            ui.add_space(4.0);
                                                        } else if let Some(media) = &msg.media_badge
                                                        {
                                                            ui.label(
                                                                RichText::new(media)
                                                                    .size(12.0)
                                                                    .color(pal.accent),
                                                            );
                                                        }

                                                        if !msg.text.is_empty() {
                                                            let spoilers_revealed = self
                                                                .revealed_spoilers
                                                                .contains(&key);
                                                            let (job, has_spoiler) =
                                                                build_rich_layout_job(
                                                                    &msg.text,
                                                                    &msg.entities,
                                                                    13.6,
                                                                    pal.text_primary,
                                                                    pal.accent,
                                                                    pal.chat_canvas,
                                                                    pal.search_fill,
                                                                    spoilers_revealed,
                                                                    (max_w - 24.0).max(180.0),
                                                                );
                                                            let lbl_resp = ui.add(
                                                                egui::Label::new(job)
                                                                    .wrap()
                                                                    .sense(Sense::click()),
                                                            );
                                                            if has_spoiler {
                                                                let tip = if spoilers_revealed {
                                                                    "Click to hide spoiler"
                                                                } else {
                                                                    "Click to reveal spoiler"
                                                                };
                                                                if lbl_resp
                                                                    .on_hover_text(tip)
                                                                    .clicked()
                                                                {
                                                                    if spoilers_revealed {
                                                                        self.revealed_spoilers
                                                                            .remove(&key);
                                                                    } else {
                                                                        self.revealed_spoilers
                                                                            .insert(key);
                                                                    }
                                                                }
                                                            }

                                                            // Fenced code blocks with language badge + Copy Code button
                                                            let code_blocks = extract_code_blocks(
                                                                &msg.text,
                                                                &msg.entities,
                                                            );
                                                            for cb in code_blocks {
                                                                ui.add_space(4.0);
                                                                Frame::new()
                                                                    .fill(pal.chat_canvas)
                                                                    .stroke(Stroke::new(
                                                                        1.0,
                                                                        pal.search_fill,
                                                                    ))
                                                                    .corner_radius(
                                                                        CornerRadius::same(7),
                                                                    )
                                                                    .inner_margin(Margin::symmetric(
                                                                        8, 6,
                                                                    ))
                                                                    .show(ui, |ui| {
                                                                        ui.horizontal(|ui| {
                                                                            let lang_lbl = if cb
                                                                                .language
                                                                                .is_empty()
                                                                            {
                                                                                "code"
                                                                            } else {
                                                                                cb.language.as_str()
                                                                            };
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    lang_lbl,
                                                                                )
                                                                                .size(10.5)
                                                                                .strong()
                                                                                .color(pal.accent),
                                                                            );
                                                                            ui.with_layout(
                                                                                Layout::right_to_left(
                                                                                    Align::Center,
                                                                                ),
                                                                                |ui| {
                                                                                    if ui
                                                                                        .small_button(
                                                                                            "Copy Code",
                                                                                        )
                                                                                        .clicked()
                                                                                    {
                                                                                        ui.ctx()
                                                                                            .copy_text(
                                                                                                cb.code
                                                                                                    .clone(),
                                                                                            );
                                                                                    }
                                                                                },
                                                                            );
                                                                        });
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                RichText::new(
                                                                                    &cb.code,
                                                                                )
                                                                                .font(
                                                                                    FontId::monospace(
                                                                                        11.5,
                                                                                    ),
                                                                                )
                                                                                .color(
                                                                                    Color32::from_rgb(
                                                                                        180, 226,
                                                                                        255,
                                                                                    ),
                                                                                ),
                                                                            )
                                                                            .wrap(),
                                                                        );
                                                                    });
                                                            }

                                                            // Clickable URL action chips when URLs exist in text (and no WebPage card duplicates them)
                                                            if msg.webpage.is_none() {
                                                                let urls = extract_urls(
                                                                    &msg.text,
                                                                    &msg.entities,
                                                                );
                                                                if !urls.is_empty() {
                                                                    ui.add_space(3.0);
                                                                    ui.horizontal_wrapped(|ui| {
                                                                        for (lbl, href) in
                                                                            urls.into_iter().take(3)
                                                                        {
                                                                            if ui
                                                                                .small_button(
                                                                                    RichText::new(format!(
                                                                                        "🔗 {}",
                                                                                        truncate_str(&lbl, 34)
                                                                                    ))
                                                                                    .size(11.0)
                                                                                    .color(pal.accent),
                                                                                )
                                                                                .clicked()
                                                                            {
                                                                                pending_open_url =
                                                                                    Some(href);
                                                                            }
                                                                        }
                                                                    });
                                                                }
                                                            }
                                                        }

                                                        // Rich Link Preview Card (Media::WebPage)
                                                        if let Some(wp) = &msg.webpage {
                                                            ui.add_space(5.0);
                                                            let wp_resp = Frame::new()
                                                                .fill(Color32::from_rgba_unmultiplied(
                                                                    94, 181, 247, 18,
                                                                ))
                                                                .corner_radius(CornerRadius::same(7))
                                                                .inner_margin(Margin::symmetric(8, 6))
                                                                .show(ui, |ui| {
                                                                    ui.horizontal(|ui| {
                                                                        let (bar, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::new(2.5, 44.0),
                                                                                Sense::hover(),
                                                                            );
                                                                        ui.painter().rect_filled(
                                                                            bar,
                                                                            CornerRadius::same(1),
                                                                            pal.accent,
                                                                        );
                                                                        ui.add_space(6.0);
                                                                        ui.vertical(|ui| {
                                                                            ui.spacing_mut()
                                                                                .item_spacing
                                                                                .y = 1.5;
                                                                            if let Some(site) =
                                                                                &wp.site_name
                                                                            {
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        site,
                                                                                    )
                                                                                    .size(11.2)
                                                                                    .strong()
                                                                                    .color(
                                                                                        pal.accent,
                                                                                    ),
                                                                                );
                                                                            }
                                                                            if let Some(title) =
                                                                                &wp.title
                                                                            {
                                                                                ui.add(
                                                                                    egui::Label::new(
                                                                                        RichText::new(title)
                                                                                            .size(12.2)
                                                                                            .strong()
                                                                                            .color(pal.text_primary),
                                                                                    )
                                                                                    .wrap(),
                                                                                );
                                                                            }
                                                                            if let Some(desc) =
                                                                                &wp.description
                                                                            {
                                                                                ui.add(
                                                                                    egui::Label::new(
                                                                                        RichText::new(
                                                                                            truncate_str(desc, 140),
                                                                                        )
                                                                                        .size(11.4)
                                                                                        .color(pal.text_secondary),
                                                                                    )
                                                                                    .wrap(),
                                                                                );
                                                                            }
                                                                        });
                                                                    });
                                                                })
                                                                .response
                                                                .interact(Sense::click());
                                                            if wp_resp
                                                                .on_hover_text(format!(
                                                                    "Open {}",
                                                                    wp.url
                                                                ))
                                                                .clicked()
                                                            {
                                                                pending_open_url =
                                                                    Some(wp.url.clone());
                                                            }
                                                        }

                                                        // Interactive Poll Card (Media::Poll)
                                                        if let Some(poll) = &msg.poll {
                                                            ui.add_space(4.0);
                                                            Frame::new()
                                                                .fill(pal.chat_canvas)
                                                                .stroke(Stroke::new(
                                                                    1.0,
                                                                    pal.search_fill,
                                                                ))
                                                                .corner_radius(CornerRadius::same(9))
                                                                .inner_margin(Margin::symmetric(
                                                                    10, 8,
                                                                ))
                                                                .show(ui, |ui| {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(
                                                                                &poll.question,
                                                                            )
                                                                            .size(13.2)
                                                                            .strong()
                                                                            .color(pal.text_primary),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                    let pkind = if poll.closed {
                                                                        "Final results"
                                                                    } else if poll.quiz {
                                                                        "Quiz"
                                                                    } else if poll.multiple_choice {
                                                                        "Multiple choice poll"
                                                                    } else {
                                                                        "Anonymous poll"
                                                                    };
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{pkind} · {} votes",
                                                                            poll.total_voters
                                                                        ))
                                                                        .size(11.0)
                                                                        .color(pal.text_secondary),
                                                                    );
                                                                    ui.add_space(6.0);
                                                                    let any_voted = poll
                                                                        .options
                                                                        .iter()
                                                                        .any(|o| o.chosen)
                                                                        || poll.closed;
                                                                    for opt in &poll.options {
                                                                        let frac = if poll
                                                                            .total_voters
                                                                            > 0
                                                                        {
                                                                            (opt.voters as f32
                                                                                / poll.total_voters
                                                                                    as f32)
                                                                                .clamp(0.0, 1.0)
                                                                        } else {
                                                                            0.0
                                                                        };
                                                                        let pct =
                                                                            (frac * 100.0).round()
                                                                                as i32;
                                                                        let row_w =
                                                                            (max_w - 48.0).max(180.0);
                                                                        let (bar_r, bar_resp) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::new(
                                                                                    row_w, 28.0,
                                                                                ),
                                                                                Sense::click(),
                                                                            );
                                                                        let bg_c = if opt.chosen {
                                                                            Color32::from_rgba_unmultiplied(
                                                                                82, 136, 193, 60,
                                                                            )
                                                                        } else if bar_resp.hovered()
                                                                        {
                                                                            pal.hover_row
                                                                        } else {
                                                                            pal.search_fill
                                                                        };
                                                                        ui.painter().rect_filled(
                                                                            bar_r,
                                                                            CornerRadius::same(6),
                                                                            bg_c,
                                                                        );
                                                                        if any_voted && frac > 0.0 {
                                                                            let fill_r = Rect::from_min_size(
                                                                                bar_r.min,
                                                                                Vec2::new(
                                                                                    bar_r.width() * frac,
                                                                                    bar_r.height(),
                                                                                ),
                                                                            );
                                                                            let fill_col =
                                                                                if opt.chosen {
                                                                                    Color32::from_rgba_unmultiplied(
                                                                                        94, 181, 247, 85,
                                                                                    )
                                                                                } else {
                                                                                    Color32::from_rgba_unmultiplied(
                                                                                        127, 145, 164, 55,
                                                                                    )
                                                                                };
                                                                            ui.painter().rect_filled(
                                                                                fill_r,
                                                                                CornerRadius::same(6),
                                                                                fill_col,
                                                                            );
                                                                        }
                                                                        let prefix = if opt.chosen {
                                                                            "✓ "
                                                                        } else {
                                                                            "○ "
                                                                        };
                                                                        ui.painter().text(
                                                                            pos2(
                                                                                bar_r.left() + 8.0,
                                                                                bar_r.center().y,
                                                                            ),
                                                                            Align2::LEFT_CENTER,
                                                                            format!(
                                                                                "{prefix}{}",
                                                                                truncate_str(
                                                                                    &opt.text, 34
                                                                                )
                                                                            ),
                                                                            FontId::proportional(
                                                                                12.0,
                                                                            ),
                                                                            pal.text_primary,
                                                                        );
                                                                        if any_voted {
                                                                            ui.painter().text(
                                                                                pos2(
                                                                                    bar_r.right()
                                                                                        - 8.0,
                                                                                    bar_r.center().y,
                                                                                ),
                                                                                Align2::RIGHT_CENTER,
                                                                                format!("{pct}%"),
                                                                                FontId::proportional(
                                                                                    11.2,
                                                                                ),
                                                                                pal.accent,
                                                                            );
                                                                        }
                                                                        if bar_resp.clicked()
                                                                            && !poll.closed
                                                                        {
                                                                            pending_poll_vote =
                                                                                Some((
                                                                                    msg.msg_id,
                                                                                    opt.option_bytes
                                                                                        .clone(),
                                                                                ));
                                                                        }
                                                                        ui.add_space(4.0);
                                                                    }
                                                                });
                                                        }

                                                        // Visual Word-Diff Edit History inside bubble (v1 → v2 → current)
                                                        if !msg.edit_history.is_empty()
                                                            && self
                                                                .expanded_edit_history
                                                                .contains(&key)
                                                        {
                                                            ui.add_space(5.0);
                                                            Frame::new()
                                                                .fill(pal.chat_canvas)
                                                                .corner_radius(CornerRadius::same(8))
                                                                .inner_margin(Margin::symmetric(8, 6))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{} (Word Diff)",
                                                                            tr.edit_history_title
                                                                        ))
                                                                        .size(11.0)
                                                                        .strong()
                                                                        .color(Color32::from_rgb(
                                                                            245, 185, 66,
                                                                        )),
                                                                    );
                                                                    let diff_w = (max_w - 36.0)
                                                                        .max(180.0);
                                                                    for (i, rev) in msg
                                                                        .edit_history
                                                                        .iter()
                                                                        .enumerate()
                                                                    {
                                                                        let next_text = msg
                                                                            .edit_history
                                                                            .get(i + 1)
                                                                            .map(|r| {
                                                                                r.previous_text
                                                                                    .as_str()
                                                                            })
                                                                            .unwrap_or(
                                                                                msg.text.as_str(),
                                                                            );
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "v{} → {} [{}]",
                                                                                i + 1,
                                                                                if i + 1
                                                                                    < msg
                                                                                        .edit_history
                                                                                        .len()
                                                                                {
                                                                                    format!(
                                                                                        "v{}",
                                                                                        i + 2
                                                                                    )
                                                                                } else {
                                                                                    "current"
                                                                                        .to_string()
                                                                                },
                                                                                format_time_full(
                                                                                    rev.edited_at
                                                                                ),
                                                                            ))
                                                                            .size(10.5)
                                                                            .color(
                                                                                pal.text_secondary,
                                                                            ),
                                                                        );
                                                                        let diff_job =
                                                                            build_diff_layout_job(
                                                                                &rev.previous_text,
                                                                                next_text,
                                                                                pal.text_secondary,
                                                                                diff_w,
                                                                            );
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                diff_job,
                                                                            )
                                                                            .wrap(),
                                                                        );
                                                                        ui.add_space(3.0);
                                                                    }
                                                                });
                                                        }

                                                        // Emoji Reaction Pills beneath bubble content
                                                        if !msg.reactions.is_empty() {
                                                            ui.add_space(4.0);
                                                            ui.horizontal_wrapped(|ui| {
                                                                ui.spacing_mut().item_spacing =
                                                                    Vec2::new(5.0, 4.0);
                                                                for rx in &msg.reactions {
                                                                    let pill_fill = if rx.chosen {
                                                                        pal.switch_on
                                                                    } else {
                                                                        Color32::from_rgba_unmultiplied(
                                                                            255, 255, 255, 22,
                                                                        )
                                                                    };
                                                                    let pill_txt = if rx.chosen {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        pal.text_primary
                                                                    };
                                                                    let btn = egui::Button::new(
                                                                        RichText::new(format!(
                                                                            "{} {}",
                                                                            rx.emoji, rx.count
                                                                        ))
                                                                        .size(11.5)
                                                                        .color(pill_txt),
                                                                    )
                                                                    .fill(pill_fill)
                                                                    .corner_radius(
                                                                        CornerRadius::same(11),
                                                                    );
                                                                    if ui.add(btn).clicked() {
                                                                        pending_reaction = Some((
                                                                            msg.msg_id,
                                                                            rx.emoji.clone(),
                                                                            rx.chosen,
                                                                        ));
                                                                    }
                                                                }
                                                            });
                                                        }

                                                        // Clean Telegram footer: optional DELETED/edited badge + timestamp + ✓✓
                                                        ui.add_space(2.0);
                                                        ui.horizontal(|ui| {
                                                            if msg.is_deleted
                                                                && self
                                                                    .config
                                                                    .ghost
                                                                    .show_deleted_mark
                                                            {
                                                                let when = msg
                                                                    .deleted_at
                                                                    .map(format_time_short)
                                                                    .unwrap_or_default();
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "DELETED {when}"
                                                                    ))
                                                                    .size(10.2)
                                                                    .strong()
                                                                    .color(Color32::from_rgb(
                                                                        245, 98, 114,
                                                                    )),
                                                                );
                                                            }

                                                            if !msg.edit_history.is_empty()
                                                                && self
                                                                    .config
                                                                    .ghost
                                                                    .show_edit_history_badges
                                                            {
                                                                let exp = self
                                                                    .expanded_edit_history
                                                                    .contains(&key);
                                                                let lbl = format!(
                                                                    "edited ({}) {}",
                                                                    msg.edit_history.len(),
                                                                    if exp { "▾" } else { "▸" }
                                                                );
                                                                if ui
                                                                    .add(
                                                                        egui::Button::new(
                                                                            RichText::new(lbl)
                                                                                .size(10.2)
                                                                                .color(
                                                                                    Color32::from_rgb(
                                                                                        245, 185,
                                                                                        66,
                                                                                    ),
                                                                                ),
                                                                        )
                                                                        .frame(false),
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    if exp {
                                                                        self.expanded_edit_history
                                                                            .remove(&key);
                                                                    } else {
                                                                        self.expanded_edit_history
                                                                            .insert(key);
                                                                    }
                                                                }
                                                            }

                                                            let ts_label = if show_secs {
                                                                format_time_hms(msg.timestamp)
                                                            } else {
                                                                format_time_short(msg.timestamp)
                                                            };
                                                            ui.label(
                                                                RichText::new(ts_label)
                                                                    .size(10.2)
                                                                    .color(if msg.is_outgoing {
                                                                        Color32::from_rgb(
                                                                            165, 200, 232,
                                                                        )
                                                                    } else {
                                                                        pal.text_secondary
                                                                    }),
                                                            );
                                                            if msg.is_outgoing {
                                                                let (cr, _) = ui
                                                                    .allocate_exact_size(
                                                                        Vec2::splat(13.0),
                                                                        Sense::hover(),
                                                                    );
                                                                paint_icon(
                                                                    ui.painter(),
                                                                    cr,
                                                                    Icon::DoubleCheck,
                                                                    pal.accent,
                                                                );
                                                            }
                                                        });
                                                    },
                                                );
                                            })
                                            .response
                                            .interact(Sense::click());

                                        // Smooth jump-to-message scroll if requested
                                        if self.scroll_to_msg_id == Some(msg.msg_id) {
                                            inner_resp.scroll_to_me(Some(Align::Center));
                                            consumed_scroll_target = true;
                                        }

                                        // Clicking a bubble while multi-select is active toggles selection
                                        if multi_select_active && inner_resp.clicked() {
                                            if !self.selected_msg_ids.remove(&msg.msg_id) {
                                                self.selected_msg_ids.insert(msg.msg_id);
                                            }
                                        }

                                        // Right-click bubble context menu: Quick React / Reply / Forward / No-Quote Forward / Select / Copy / Edit / Pin / Delete
                                        inner_resp.context_menu(|ui| {
                                            ui.horizontal(|ui| {
                                                for emo in ["👍", "❤️", "🔥", "😂", "😮", "😢"] {
                                                    let already = msg
                                                        .reactions
                                                        .iter()
                                                        .any(|r| r.emoji == emo && r.chosen);
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(emo).size(15.0),
                                                            )
                                                            .frame(already),
                                                        )
                                                        .clicked()
                                                    {
                                                        pending_reaction = Some((
                                                            msg.msg_id,
                                                            emo.to_string(),
                                                            already,
                                                        ));
                                                        ui.close();
                                                    }
                                                }
                                            });
                                            ui.separator();
                                            if ui.button(tr.reply).clicked() {
                                                self.editing_msg = None;
                                                self.reply_to_msg = Some((
                                                    msg.msg_id,
                                                    truncate_str(&msg.text, 44),
                                                ));
                                                ui.close();
                                            }
                                            if ui.button(tr.forward_message).clicked() {
                                                pending_forward = Some((vec![msg.msg_id], false));
                                                ui.close();
                                            }
                                            if ui.button(tr.forward_no_quote).clicked() {
                                                pending_forward = Some((vec![msg.msg_id], true));
                                                ui.close();
                                            }
                                            if ui.button(tr.select_message).clicked() {
                                                self.selected_msg_ids.insert(msg.msg_id);
                                                ui.close();
                                            }
                                            if ui.button(tr.copy).clicked() {
                                                ui.ctx().copy_text(msg.text.clone());
                                                ui.close();
                                            }
                                            if !msg.is_deleted
                                                && !msg.text.is_empty()
                                                && ui.button(tr.edit_message).clicked()
                                            {
                                                pending_edit =
                                                    Some((msg.msg_id, msg.text.clone()));
                                                ui.close();
                                            }
                                            if ui.button(tr.pin_message).clicked() {
                                                let prev = if !msg.text.is_empty() {
                                                    msg.text.clone()
                                                } else {
                                                    msg.attachment_name
                                                        .clone()
                                                        .unwrap_or_else(|| "Pinned message".into())
                                                };
                                                pending_pin = Some((msg.msg_id, prev));
                                                ui.close();
                                            }
                                            if let Some(p) = &msg.attachment_path {
                                                if ui.button(tr.open_file).clicked() {
                                                    pending_open_path = Some(p.clone());
                                                    ui.close();
                                                }
                                            } else if msg.has_remote_media
                                                && ui.button(tr.download_media).clicked()
                                            {
                                                pending_download_id = Some(msg.msg_id);
                                                ui.close();
                                            }
                                            if !msg.edit_history.is_empty()
                                                && ui.button(tr.edit_history_title).clicked()
                                            {
                                                if !self.expanded_edit_history.remove(&key) {
                                                    self.expanded_edit_history.insert(key);
                                                }
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui
                                                .button(
                                                    RichText::new(tr.delete_message)
                                                        .color(Color32::from_rgb(239, 91, 91)),
                                                )
                                                .clicked()
                                            {
                                                pending_delete_id = Some(msg.msg_id);
                                                ui.close();
                                            }
                                        });
                                    };

                                    if !msg.is_outgoing && is_group {
                                        // Screenshot 1: 34px sender avatar on the left of incoming group bubbles!
                                        ui.horizontal_top(|ui| {
                                            let (av_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(34.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                av_rect.center(),
                                                16.0,
                                                sender_col,
                                            );
                                            ui.painter().text(
                                                av_rect.center(),
                                                Align2::CENTER_CENTER,
                                                initials_for(&msg.sender_name),
                                                FontId::proportional(11.5),
                                                Color32::WHITE,
                                            );
                                            ui.add_space(6.0);
                                            render_bubble(ui);
                                        });
                                    } else {
                                        ui.with_layout(Layout::top_down(align), |ui| {
                                            render_bubble(ui);
                                        });
                                    }
                                    ui.add_space(if self.config.compact_bubbles { 3.0 } else { 5.0 });
                                }
                                if self.scroll_to_bottom_now {
                                    let (end_r, _) =
                                        ui.allocate_exact_size(Vec2::new(1.0, 2.0), Sense::hover());
                                    ui.scroll_to_rect(end_r, Some(Align::BOTTOM));
                                    self.scroll_to_bottom_now = false;
                                }
                            });

                        // Auto-trigger scroll-up history pagination when user scrolls to the very top
                        if scroll_out.state.clamped_offset().y <= 2.0
                            && scroll_out.content_size.y > scroll_out.inner_rect.height() + 40.0
                            && matches!(self.auth_stage, AuthStage::Authorized { .. })
                            && self.loading_older_chat != Some(active_chat.peer_id)
                            && !self.exhausted_older_chats.contains(&active_chat.peer_id)
                        {
                            pending_load_older = true;
                        }

                        // Floating "Jump to Bottom" (↓) circular button when scrolled up in chat
                        let dist_from_bottom = (scroll_out.content_size.y
                            - (scroll_out.state.clamped_offset().y + scroll_out.inner_rect.height()))
                        .max(0.0);
                        if dist_from_bottom > 140.0 && !hovering_files {
                            let btn_center = pos2(
                                canvas_rect.right() - 28.0,
                                canvas_rect.bottom() - 28.0,
                            );
                            let btn_rect = Rect::from_center_size(btn_center, Vec2::splat(38.0));
                            let btn_resp = ui
                                .interact(
                                    btn_rect,
                                    Id::unique(("tg_jump_bottom", active_chat.peer_id)),
                                    Sense::click(),
                                )
                                .on_hover_text(tr.scroll_to_bottom);
                            let fill = if btn_resp.hovered() {
                                pal.hover_row
                            } else {
                                pal.sidebar_bg
                            };
                            ui.painter().circle(
                                btn_center,
                                19.0,
                                fill,
                                Stroke::new(1.0, pal.hairline),
                            );
                            paint_icon(
                                ui.painter(),
                                btn_rect.shrink(9.0),
                                Icon::ChevronDown,
                                if btn_resp.hovered() {
                                    pal.text_primary
                                } else {
                                    pal.icon_muted
                                },
                            );
                            if active_chat.unread_count > 0 {
                                let badge_pos = pos2(btn_center.x, btn_rect.top() - 2.0);
                                let badge_txt = active_chat.unread_count.to_string();
                                let bw = (badge_txt.len() as f32 * 6.5 + 10.0).max(18.0);
                                let b_rect =
                                    Rect::from_center_size(badge_pos, Vec2::new(bw, 16.0));
                                ui.painter().rect_filled(
                                    b_rect,
                                    CornerRadius::same(8),
                                    pal.switch_on,
                                );
                                ui.painter().text(
                                    badge_pos,
                                    Align2::CENTER_CENTER,
                                    badge_txt,
                                    FontId::proportional(10.0),
                                    Color32::WHITE,
                                );
                            }
                            if btn_resp.clicked() {
                                self.scroll_to_bottom_now = true;
                            }
                        }

                        // Drag & Drop visual overlay when hovering files over the chat
                        if hovering_files {
                            ui.painter().rect_filled(
                                canvas_rect,
                                CornerRadius::ZERO,
                                Color32::from_rgba_unmultiplied(23, 33, 43, 210),
                            );
                            let drop_box = canvas_rect.shrink(32.0);
                            ui.painter().rect_stroke(
                                drop_box,
                                CornerRadius::same(14),
                                Stroke::new(2.0, pal.accent),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                drop_box.center(),
                                Align2::CENTER_CENTER,
                                format!("{} ({})", tr.drop_files_hint, active_chat.title),
                                FontId::proportional(17.0),
                                pal.accent,
                            );
                        }
                    });

                if consumed_scroll_target {
                    self.scroll_to_msg_id = None;
                }
                if let Some(target_mid) = pending_jump_id {
                    self.jump_to_message(active_chat.peer_id, target_mid, now_ui_sec);
                }
                if let Some((mid, emoji, chosen)) = pending_reaction {
                    self.toggle_reaction(active_chat.clone(), mid, emoji, chosen);
                }
                if let Some((mid, opt_bytes)) = pending_poll_vote {
                    self.vote_poll(active_chat.clone(), mid, opt_bytes);
                }
                if let Some((ids, drop_author)) = pending_forward {
                    self.open_forward_picker(active_chat.clone(), ids, drop_author);
                }
                if pending_load_older {
                    self.load_older_messages(active_chat.clone());
                }
                if let Some(url) = pending_open_url {
                    self.open_url_safe(ui.ctx(), &url);
                }
                if let Some((mid, orig_text)) = pending_edit {
                    self.reply_to_msg = None;
                    self.editing_msg = Some((mid, truncate_str(&orig_text, 44)));
                    self.composer_text = orig_text;
                }
                if let Some((mid, prev)) = pending_pin {
                    self.pin_message(active_chat.clone(), mid, prev);
                }
                if let Some(mid) = pending_delete_id {
                    self.delete_message(active_chat.clone(), mid);
                }
                if let Some(mid) = pending_download_id {
                    let dest_dir = self.data_dir.join("downloads");
                    let _ = self.cmd_tx.send(BackendCommand::DownloadMedia {
                        chat: active_chat.clone(),
                        msg_id: mid,
                        dest_dir,
                    });
                }
                if let Some(path_str) = pending_open_path {
                    self.open_file_safe(std::path::Path::new(&path_str));
                }
                if let Some((img_path, caption)) = pending_lightbox {
                    self.lightbox_zoom = 1.0;
                    self.lightbox_image = Some((img_path, caption));
                }
                if let Some((fname, fpath)) = pending_text_view {
                    if let Ok(bytes) = std::fs::read(&fpath) {
                        let cap = bytes.len().min(512 * 1024);
                        let content = String::from_utf8_lossy(&bytes[..cap]).into_owned();
                        self.text_viewer = Some((fname, fpath, content));
                    }
                }
            });
    }

    // ─── Screenshot 2: Slide-Out Left Navigation Drawer ─────────────────────────

    fn render_drawer(&mut self, ctx: &egui::Context) {
        if !self.drawer_open {
            return;
        }
        let pal = self.palette();
        let tr = strings(self.config.language);
        let screen = ctx.content_rect();
        let drawer_w = 276.0;
        let mut config_changed = false;

        // Dimmed backdrop scrim covering everything to the right of the drawer
        Area::new(Id::unique("tg_drawer_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(145));
                if resp.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                    self.drawer_open = false;
                }
            });

        let (acc_name, _acc_user, _acc_phone, acc_id, _dc) = self.current_account_display();
        let self_av_drawer = self
            .my_profile
            .avatar_path
            .clone()
            .and_then(|p| self.get_or_load_avatar_texture(ctx, &p));
        let top_bar_h = 28.0;
        let drawer_h = (screen.height() - top_bar_h).max(200.0);

        Area::new(Id::unique("tg_drawer_panel"))
            .order(Order::Foreground)
            .fixed_pos(pos2(screen.min.x, screen.min.y + top_bar_h))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(drawer_w, drawer_h));
                        ui.set_max_size(Vec2::new(drawer_w, drawer_h));

                        // Drawer profile header
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .inner_margin(Margin {
                                left: 20,
                                right: 16,
                                top: 20,
                                bottom: 14,
                            })
                            .show(ui, |ui| {
                                let (av_rect, av_resp) =
                                    ui.allocate_exact_size(Vec2::splat(52.0), Sense::click());
                                if let Some(tex) =
                                    self_av_drawer.as_ref().filter(|_| !self.config.streamer_mode)
                                {
                                    ui.painter().image(
                                        tex.id(),
                                        av_rect,
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().circle_filled(
                                        av_rect.center(),
                                        26.0,
                                        avatar_color_for(acc_id),
                                    );
                                    ui.painter().text(
                                        av_rect.center(),
                                        Align2::CENTER_CENTER,
                                        initials_for(&acc_name),
                                        FontId::proportional(18.0),
                                        Color32::WHITE,
                                    );
                                }
                                if av_resp.clicked() {
                                    self.drawer_open = false;
                                    self.editing_bio = false;
                                    if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                        let _ = self.cmd_tx.send(BackendCommand::LoadMyProfile);
                                    }
                                    self.active_modal = ActiveModal::Profile;
                                }

                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&acc_name)
                                                    .size(14.0)
                                                    .strong()
                                                    .color(pal.text_primary),
                                            );
                                            let (sr, _) = ui.allocate_exact_size(
                                                Vec2::splat(14.0),
                                                Sense::hover(),
                                            );
                                            paint_icon(ui.painter(), sr, Icon::Star, pal.accent);
                                        });
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr.onrustgram_settings)
                                                        .size(12.0)
                                                        .color(pal.accent),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.drawer_open = false;
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::OnRustGram);
                                        }
                                    });

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let chev = if self.drawer_accounts_expanded {
                                            Icon::ChevronUp
                                        } else {
                                            Icon::ChevronDown
                                        };
                                        if icon_button(
                                            ui,
                                            chev,
                                            24.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        )
                                        .clicked()
                                        {
                                            self.drawer_accounts_expanded =
                                                !self.drawer_accounts_expanded;
                                        }
                                    });
                                });
                            });

                        // Scrollable drawer body above the pinned footer so items never overlap the version label
                        ScrollArea::vertical()
                            .id_salt("tg_drawer_menu_scroll")
                            .max_height((drawer_h - 198.0).max(160.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;

                        // Expandable Multi-Account Switcher (matching Screenshot 2!)
                        if self.drawer_accounts_expanded {
                            let accounts_snap = self.config.accounts.clone();
                            let active_acc_id = self.config.active_account_id.clone();
                            let mut switch_target: Option<String> = None;

                            for slot in accounts_snap {
                                let is_active_slot = slot.id == active_acc_id;
                                let display_label = if is_active_slot {
                                    acc_name.clone()
                                } else {
                                    slot.label.clone()
                                };
                                let (r1, resp1) = ui.allocate_exact_size(
                                    Vec2::new(drawer_w, 40.0),
                                    Sense::click(),
                                );
                                if is_active_slot {
                                    ui.painter().rect_filled(
                                        r1,
                                        CornerRadius::ZERO,
                                        Color32::from_rgba_unmultiplied(94, 181, 247, 22),
                                    );
                                } else if resp1.hovered() {
                                    ui.painter().rect_filled(r1, CornerRadius::ZERO, pal.hover_row);
                                }
                                let av1 = pos2(r1.left() + 34.0, r1.center().y);
                                let av_seed = if is_active_slot { acc_id } else { slot.user_id.max(1) };
                                ui.painter()
                                    .circle_filled(av1, 13.0, avatar_color_for(av_seed));
                                ui.painter().text(
                                    av1,
                                    Align2::CENTER_CENTER,
                                    initials_for(&display_label),
                                    FontId::proportional(9.5),
                                    Color32::WHITE,
                                );
                                ui.painter().text(
                                    pos2(r1.left() + 62.0, r1.center().y),
                                    Align2::LEFT_CENTER,
                                    truncate_str(&display_label, 22),
                                    FontId::proportional(13.0),
                                    if is_active_slot {
                                        pal.accent
                                    } else {
                                        pal.text_primary
                                    },
                                );
                                if is_active_slot {
                                    ui.painter().text(
                                        pos2(r1.right() - 16.0, r1.center().y),
                                        Align2::RIGHT_CENTER,
                                        "✓",
                                        FontId::proportional(12.5),
                                        pal.accent,
                                    );
                                } else if resp1.clicked() {
                                    switch_target = Some(slot.id.clone());
                                }
                            }
                            if let Some(tid) = switch_target {
                                self.drawer_open = false;
                                self.switch_to_account(&tid);
                            }

                            // "+ Add Account" row
                            let (r2, resp2) = ui.allocate_exact_size(
                                Vec2::new(drawer_w, 40.0),
                                Sense::click(),
                            );
                            if resp2.hovered() {
                                ui.painter().rect_filled(r2, CornerRadius::ZERO, pal.hover_row);
                            }
                            let av2 = pos2(r2.left() + 34.0, r2.center().y);
                            ui.painter().circle_filled(av2, 12.0, pal.switch_on);
                            ui.painter().text(
                                av2,
                                Align2::CENTER_CENTER,
                                "+",
                                FontId::proportional(16.0),
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                pos2(r2.left() + 62.0, r2.center().y),
                                Align2::LEFT_CENTER,
                                tr.add_account,
                                FontId::proportional(13.0),
                                pal.text_primary,
                            );
                            if resp2.clicked() {
                                self.drawer_open = false;
                                if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                    self.add_new_account_slot();
                                } else {
                                    self.open_auth_modal();
                                }
                            }
                        }

                        draw_hairline(ui, drawer_w, pal.hairline);

                        // My Profile row
                        if drawer_menu_item(ui, drawer_w, Icon::User, tr.my_profile, pal).clicked()
                        {
                            self.drawer_open = false;
                            self.editing_bio = false;
                            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                let _ = self.cmd_tx.send(BackendCommand::LoadMyProfile);
                            }
                            self.active_modal = ActiveModal::Profile;
                        }

                        draw_hairline(ui, drawer_w, pal.hairline);

                        if drawer_menu_item(ui, drawer_w, Icon::Group, tr.new_group, pal).clicked()
                        {
                            self.drawer_open = false;
                            self.new_group_title.clear();
                            self.new_group_members.clear();
                            self.active_modal = ActiveModal::CreateGroup;
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Megaphone, tr.new_channel, pal)
                            .clicked()
                        {
                            self.drawer_open = false;
                            self.new_channel_title.clear();
                            self.new_channel_about.clear();
                            self.active_modal = ActiveModal::CreateChannel;
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Contacts, tr.contacts, pal)
                            .clicked()
                        {
                            self.drawer_open = false;
                            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                let _ = self.cmd_tx.send(BackendCommand::LoadContacts);
                            }
                            self.active_modal = ActiveModal::Contacts;
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Phone, tr.calls, pal).clicked() {
                            self.drawer_open = false;
                            self.active_modal = ActiveModal::Calls;
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Bookmark, tr.saved_messages, pal)
                            .clicked()
                        {
                            self.drawer_open = false;
                            if let Some(saved) = self
                                .chats
                                .iter()
                                .find(|c| c.kind == ChatKind::SavedMessages)
                                .cloned()
                            {
                                self.select_chat(saved);
                            }
                        }
                        if drawer_menu_item(
                            ui,
                            drawer_w,
                            Icon::Envelope,
                            tr.read_all_on_server,
                            pal,
                        )
                        .clicked()
                        {
                            self.drawer_open = false;
                            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                let _ = self.cmd_tx.send(BackendCommand::MarkAllRead);
                            } else {
                                for c in self.chats.clone() {
                                    let _ = self.store.clear_unread(c.peer_id);
                                }
                                self.refresh_local_state();
                                self.toast =
                                    Some(("Marked all unread chats as read.".into(), false));
                            }
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Gear, tr.settings, pal).clicked() {
                            self.drawer_open = false;
                            self.active_modal = ActiveModal::Settings(SettingsPage::Main);
                        }

                        // Night Mode live switch row (exact Screenshot 2!)
                        if drawer_toggle_item(
                            ui,
                            drawer_w,
                            Icon::Moon,
                            tr.night_mode,
                            &mut self.config.night_mode,
                            pal,
                        ) {
                            config_changed = true;
                        }

                        // Ghost Mode live switch row (exact Screenshot 2!)
                        if drawer_toggle_item(
                            ui,
                            drawer_w,
                            Icon::Ghost,
                            tr.ghost_mode,
                            &mut self.config.ghost.ghost_mode,
                            pal,
                        ) {
                            config_changed = true;
                        }

                        // Streamer Mode 1-click privacy blur switch (Ctrl+Shift+S)
                        if drawer_toggle_item(
                            ui,
                            drawer_w,
                            Icon::Eye,
                            tr.streamer_mode,
                            &mut self.config.streamer_mode,
                            pal,
                        ) {
                            config_changed = true;
                        }

                        // Lock App row (Ctrl+L)
                        if drawer_menu_item(ui, drawer_w, Icon::Lock, tr.lock_now, pal).clicked() {
                            self.lock_app_now();
                        }
                            });

                        draw_hairline(ui, drawer_w, pal.hairline);

                        // Footer pinned to bottom of drawer
                        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                            Frame::new()
                                .inner_margin(Margin {
                                    left: 22,
                                    right: 16,
                                    top: 10,
                                    bottom: 16,
                                })
                                .show(ui, |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!(
                                                    "Version 1.2.1 {} – {}",
                                                    std::env::consts::ARCH,
                                                    tr.about
                                                ))
                                                .size(11.5)
                                                .color(pal.text_secondary),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.drawer_open = false;
                                        self.active_modal =
                                            ActiveModal::Settings(SettingsPage::About);
                                    }
                                    ui.label(
                                        RichText::new("OnRustGram Desktop")
                                            .size(12.0)
                                            .strong()
                                            .color(pal.text_secondary),
                                    );
                                });
                        });
                    });
            });

        if config_changed {
            self.persist_config(ctx);
        }
    }

    // ─── Centered Modals (Screenshots 3, 4, 5, 6 + Auth) ────────────────────────

    fn render_active_modal(&mut self, ctx: &egui::Context, allow_scrim_close: bool) {
        if self.active_modal == ActiveModal::None {
            return;
        }
        let screen = ctx.content_rect();

        // Dark backdrop scrim behind centered modal
        Area::new(Id::unique("tg_modal_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(150));
                if allow_scrim_close
                    && (resp.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)))
                {
                    self.active_modal = ActiveModal::None;
                }
            });

        match self.active_modal {
            ActiveModal::None => {}
            ActiveModal::Settings(page) => self.render_settings_modal(ctx, page),
            ActiveModal::Profile => self.render_profile_modal(ctx),
            ActiveModal::ProfileQr => self.render_profile_qr_modal(ctx),
            ActiveModal::Contacts => self.render_contacts_modal(ctx),
            ActiveModal::Calls => self.render_calls_modal(ctx),
            ActiveModal::Auth => self.render_auth_modal(ctx),
            ActiveModal::CreateGroup => self.render_create_group_modal(ctx),
            ActiveModal::CreateChannel => self.render_create_channel_modal(ctx),
            ActiveModal::AddContact => self.render_add_contact_modal(ctx),
            ActiveModal::ForwardPicker => self.render_forward_picker_modal(ctx),
        }
    }

    // ─── Screenshot 3: Settings Modal + OnRustGram Settings Sub-Page ────────────

    fn render_settings_modal(&mut self, ctx: &egui::Context, page: SettingsPage) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 400.0;
        let max_h = (ctx.content_rect().height() - 56.0).clamp(440.0, 720.0);
        let (acc_name, acc_user, _phone, acc_id, _dc) = self.current_account_display();
        let mut config_changed = false;

        Area::new(Id::unique("tg_settings_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(max_h);

                        // Modal header
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 14))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if page != SettingsPage::Main {
                                        if icon_button(
                                            ui,
                                            Icon::Back,
                                            24.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Main);
                                        }
                                        ui.add_space(6.0);
                                    }
                                    let heading = match page {
                                        SettingsPage::Main => tr.settings,
                                        SettingsPage::OnRustGram => tr.onrustgram_settings,
                                        SettingsPage::ForensicFeed => tr.forensic_feed,
                                        SettingsPage::AdFilters => tr.ad_spam_filter,
                                        SettingsPage::Proxy => tr.proxy_settings,
                                        SettingsPage::Passcode => tr.passcode_lock,
                                        SettingsPage::ActiveSessions => tr.active_sessions,
                                        SettingsPage::Language => tr.language_title,
                                        SettingsPage::Notifications => tr.notifications,
                                        SettingsPage::ChatSettings => tr.chat_settings,
                                        SettingsPage::ChatFolders => tr.chat_folders,
                                        SettingsPage::About => "OnRustGram Desktop (GPLv3)",
                                    };
                                    ui.label(
                                        RichText::new(heading)
                                            .size(16.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Close,
                                            24.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal = ActiveModal::None;
                                        }
                                        if page == SettingsPage::Main {
                                            let dots = icon_button(
                                                ui,
                                                Icon::DotsVertical,
                                                24.0,
                                                pal.icon_muted,
                                                pal.text_primary,
                                            );
                                            dots.context_menu(|ui| {
                                                if ui.button("Open Data Folder").clicked() {
                                                    open_path_in_os(&self.data_dir);
                                                    ui.close();
                                                }
                                                if matches!(
                                                    self.auth_stage,
                                                    AuthStage::Authorized { .. }
                                                ) {
                                                    if ui.button("Sync Dialogs").clicked() {
                                                        let _ = self
                                                            .cmd_tx
                                                            .send(BackendCommand::LoadDialogs);
                                                        ui.close();
                                                    }
                                                    if ui.button("Sign Out").clicked() {
                                                        let _ = self
                                                            .cmd_tx
                                                            .send(BackendCommand::SignOut);
                                                        self.active_modal = ActiveModal::None;
                                                        ui.close();
                                                    }
                                                }
                                            });
                                            if dots.clicked() {
                                                open_path_in_os(&self.data_dir);
                                            }
                                            if icon_button(
                                                ui,
                                                Icon::Search,
                                                24.0,
                                                if self.settings_search_open {
                                                    pal.accent
                                                } else {
                                                    pal.icon_muted
                                                },
                                                pal.text_primary,
                                            )
                                            .clicked()
                                            {
                                                self.settings_search_open =
                                                    !self.settings_search_open;
                                                if !self.settings_search_open {
                                                    self.settings_search.clear();
                                                }
                                            }
                                        }
                                    });
                                });
                                if page == SettingsPage::Main && self.settings_search_open {
                                    ui.add_space(8.0);
                                    Frame::new()
                                        .fill(pal.search_fill)
                                        .corner_radius(CornerRadius::same(12))
                                        .inner_margin(Margin::symmetric(10, 5))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(
                                                TextEdit::singleline(&mut self.settings_search)
                                                    .frame(Frame::NONE)
                                                    .hint_text(
                                                        RichText::new(tr.search)
                                                            .color(pal.text_secondary),
                                                    )
                                                    .desired_width(f32::INFINITY),
                                            );
                                        });
                                }
                            });

                        ScrollArea::vertical()
                            .id_salt("tg_settings_scroll")
                            .max_height(max_h - 54.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;

                                match page {
                                    SettingsPage::Main => {
                                        let self_av = self
                                            .my_profile
                                            .avatar_path
                                            .clone()
                                            .and_then(|p| self.get_or_load_avatar_texture(ctx, &p));
                                        // Profile card block (exact Screenshot 3!)
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(20, 10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let (av, _) = ui.allocate_exact_size(
                                                        Vec2::splat(60.0),
                                                        Sense::hover(),
                                                    );
                                                    if let Some(tex) = self_av.as_ref().filter(|_| !self.config.streamer_mode) {
                                                        ui.painter().image(
                                                            tex.id(),
                                                            av,
                                                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                                            Color32::WHITE,
                                                        );
                                                    } else {
                                                        ui.painter().circle_filled(
                                                            av.center(),
                                                            30.0,
                                                            avatar_color_for(acc_id),
                                                        );
                                                        ui.painter().text(
                                                            av.center(),
                                                            Align2::CENTER_CENTER,
                                                            initials_for(&acc_name),
                                                            FontId::proportional(20.0),
                                                            Color32::WHITE,
                                                        );
                                                    }
                                                    ui.add_space(12.0);
                                                    ui.vertical(|ui| {
                                                        ui.spacing_mut().item_spacing.y = 2.0;
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(&acc_name)
                                                                    .size(15.0)
                                                                    .strong()
                                                                    .color(pal.text_primary),
                                                            );
                                                            let (sr, _) = ui.allocate_exact_size(
                                                                Vec2::splat(14.0),
                                                                Sense::hover(),
                                                            );
                                                            paint_icon(
                                                                ui.painter(),
                                                                sr,
                                                                Icon::Star,
                                                                pal.accent,
                                                            );
                                                        });
                                                        ui.label(
                                                            RichText::new(acc_id.to_string())
                                                                .size(12.5)
                                                                .color(pal.text_primary),
                                                        );
                                                        ui.label(
                                                            RichText::new(&acc_user)
                                                                .size(12.5)
                                                                .color(pal.text_secondary),
                                                        );
                                                    });
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if icon_button(
                                                                ui,
                                                                Icon::Qr,
                                                                24.0,
                                                                pal.accent,
                                                                pal.text_primary,
                                                            )
                                                            .clicked()
                                                            {
                                                                self.active_modal =
                                                                    ActiveModal::ProfileQr;
                                                            }
                                                        },
                                                    );
                                                });
                                            });

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        let sq = self.settings_search.trim().to_lowercase();
                                        let matches_sq = |lbl: &str| {
                                            sq.is_empty() || lbl.to_lowercase().contains(&sq)
                                        };

                                        // Highlighted ★ OnRustGram Settings row
                                        if matches_sq(tr.onrustgram_settings)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Star,
                                                tr.onrustgram_settings,
                                                None,
                                                pal.accent,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::OnRustGram);
                                        }

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        // Standard Telegram settings rows — EVERY row is functional!
                                        if matches_sq(tr.my_account)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::User,
                                                tr.my_account,
                                                None,
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.open_auth_modal();
                                        }
                                        if matches_sq(tr.notifications)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Bell,
                                                tr.notifications,
                                                Some(if self.config.notifications_enabled {
                                                    tr.on_label
                                                } else {
                                                    tr.off_label
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Notifications);
                                        }
                                        if matches_sq(tr.privacy_security)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Lock,
                                                tr.privacy_security,
                                                Some(if self.config.ghost.ghost_mode {
                                                    "Ghost"
                                                } else {
                                                    "Standard"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::OnRustGram);
                                        }
                                        if matches_sq(tr.chat_settings)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::ChatBubble,
                                                tr.chat_settings,
                                                None,
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ChatSettings);
                                        }
                                        if matches_sq(tr.chat_folders)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Folder,
                                                tr.chat_folders,
                                                Some(if self.config.show_folder_tabs {
                                                    "Tabs"
                                                } else {
                                                    "Classic"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ChatFolders);
                                        }
                                        if matches_sq(tr.advanced)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Sliders,
                                                tr.proxy_settings,
                                                Some(if self.config.proxy.enabled {
                                                    "SOCKS5 On"
                                                } else {
                                                    "Direct"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Proxy);
                                        }
                                        if matches_sq(tr.passcode_lock)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Lock,
                                                tr.passcode_lock,
                                                Some(if self.config.has_passcode() {
                                                    "Protected"
                                                } else {
                                                    "Off"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Passcode);
                                        }
                                        if matches_sq(tr.active_sessions)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::ShieldStar,
                                                tr.active_sessions,
                                                Some(&self.active_sessions.len().to_string()),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            if matches!(self.auth_stage, AuthStage::Authorized { .. })
                                            {
                                                let _ = self
                                                    .cmd_tx
                                                    .send(BackendCommand::LoadActiveSessions);
                                            }
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ActiveSessions);
                                        }
                                        if matches_sq(tr.speakers_camera)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Speaker,
                                                tr.speakers_camera,
                                                Some(if self.config.notification_sounds {
                                                    "Audio On"
                                                } else {
                                                    "Muted"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Notifications);
                                        }
                                        if matches_sq(tr.battery_animations)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Battery,
                                                tr.battery_animations,
                                                Some(if self.config.compact_bubbles {
                                                    "Compact"
                                                } else {
                                                    "Normal"
                                                }),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ChatSettings);
                                        }
                                        if matches_sq(tr.language)
                                            && modal_menu_row(
                                                ui,
                                                modal_w,
                                                Icon::Language,
                                                tr.language,
                                                Some(self.config.language.display_name()),
                                                pal.icon_muted,
                                                pal,
                                            )
                                            .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Language);
                                        }

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        // Smooth, jitter-free Telegram Desktop Interface Scale (presets + release-to-apply slider!)
                                        if drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Eye,
                                            tr.default_scale,
                                            &mut self.config.default_scale,
                                            pal,
                                        ) {
                                            if self.config.default_scale {
                                                self.pending_scale_percent = 100;
                                            } else {
                                                self.pending_scale_percent =
                                                    self.config.scale_percent;
                                            }
                                            config_changed = true;
                                        }
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(20, 8))
                                            .show(ui, |ui| {
                                                // One-click clean Telegram Desktop scale presets
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::new(6.0, 4.0);
                                                    for pct in [85u32, 100, 110, 125, 150] {
                                                        let active = if self.config.default_scale {
                                                            pct == 100
                                                        } else {
                                                            self.config.scale_percent == pct
                                                        };
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(format!(
                                                                        "{pct}%"
                                                                    ))
                                                                    .size(11.5)
                                                                    .color(if active {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        pal.text_primary
                                                                    }),
                                                                )
                                                                .fill(if active {
                                                                    pal.switch_on
                                                                } else {
                                                                    pal.search_fill
                                                                })
                                                                .corner_radius(
                                                                    CornerRadius::same(8),
                                                                ),
                                                            )
                                                            .clicked()
                                                        {
                                                            self.config.default_scale = pct == 100;
                                                            self.config.scale_percent = pct;
                                                            self.pending_scale_percent = pct;
                                                            config_changed = true;
                                                        }
                                                    }
                                                });
                                                ui.add_space(6.0);
                                                ui.spacing_mut().slider_width = modal_w - 110.0;
                                                let mut commit_scale = false;
                                                ui.horizontal(|ui| {
                                                    ui.add_enabled_ui(
                                                        !self.config.default_scale,
                                                        |ui| {
                                                            let sresp = ui.add(
                                                                egui::Slider::new(
                                                                    &mut self.pending_scale_percent,
                                                                    75..=150,
                                                                )
                                                                .show_value(false)
                                                                .step_by(5.0),
                                                            );
                                                            // Only commit zoom when drag finishes so the slider never jumps under the mouse!
                                                            if sresp.drag_stopped()
                                                                || (sresp.changed()
                                                                    && !sresp.dragged())
                                                            {
                                                                commit_scale = true;
                                                            }
                                                        },
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "{}%",
                                                                    if self.config.default_scale {
                                                                        100
                                                                    } else {
                                                                        self.pending_scale_percent
                                                                    }
                                                                ))
                                                                .size(12.5)
                                                                .strong()
                                                                .color(pal.accent),
                                                            );
                                                        },
                                                    );
                                                });
                                                if commit_scale {
                                                    self.config.scale_percent =
                                                        self.pending_scale_percent;
                                                    config_changed = true;
                                                }
                                                ui.add_space(3.0);
                                                ui.label(
                                                    RichText::new(tr.scale_hint)
                                                        .size(10.8)
                                                        .color(pal.text_secondary),
                                                );
                                            });

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.export_archive,
                                            None,
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            if let Some(id) = self
                                                .selected_chat_id
                                                .or_else(|| self.chats.first().map(|c| c.peer_id))
                                            {
                                                self.export_chat(id);
                                                self.active_modal = ActiveModal::None;
                                            }
                                        }
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Question,
                                            tr.telegram_faq,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::About);
                                        }
                                        ui.add_space(10.0);
                                    }

                                    SettingsPage::OnRustGram => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Ghost,
                                            tr.ghost_master,
                                            &mut self.config.ghost.ghost_mode,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::DoubleCheck,
                                            tr.dont_read_messages,
                                            &mut self.config.ghost.dont_read_messages,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Send,
                                            tr.mark_read_after_reply,
                                            &mut self.config.ghost.mark_read_after_reply,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Pencil,
                                            tr.dont_send_typing,
                                            &mut self.config.ghost.dont_send_typing,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Moon,
                                            tr.stay_offline,
                                            &mut self.config.ghost.stay_offline,
                                            pal,
                                        );

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Trash,
                                            tr.save_deleted,
                                            &mut self.config.ghost.save_deleted_messages,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.save_edits,
                                            &mut self.config.ghost.save_edit_history,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Eye,
                                            tr.show_deleted_mark,
                                            &mut self.config.ghost.show_deleted_mark,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            tr.show_edit_btn,
                                            &mut self.config.ghost.show_edit_history_badges,
                                            pal,
                                        );

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        let forensic_badge = format!(
                                            "{} del · {} edit",
                                            self.stats_deleted, self.stats_edited
                                        );
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.forensic_feed,
                                            Some(&forensic_badge),
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::ForensicFeed);
                                        }
                                        let ad_badge = if self.config.ad_filter_enabled {
                                            format!("On ({})", self.config.ad_filter_patterns.len())
                                        } else {
                                            "Off".to_string()
                                        };
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            tr.ad_spam_filter,
                                            Some(&ad_badge),
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::AdFilters);
                                        }
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Lock,
                                            tr.passcode_lock,
                                            Some(if self.config.has_passcode() {
                                                "Encrypted"
                                            } else {
                                                "Off"
                                            }),
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::Passcode);
                                        }

                                        if !self.config.ghost.per_chat_ghost_disabled.is_empty() {
                                            recessed_band(ui, modal_w, 8.0, pal.recessed_band);
                                            Frame::new()
                                                .inner_margin(Margin::symmetric(20, 10))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new("Per-Chat Ghost Exceptions (Normal Read Receipts):")
                                                            .size(12.0)
                                                            .strong()
                                                            .color(pal.text_primary),
                                                    );
                                                    ui.add_space(4.0);
                                                    let overrides: Vec<i64> = self
                                                        .config
                                                        .ghost
                                                        .per_chat_ghost_disabled
                                                        .iter()
                                                        .copied()
                                                        .collect();
                                                    let mut remove_override = None;
                                                    for pid in overrides {
                                                        let name = self
                                                            .chats
                                                            .iter()
                                                            .find(|c| c.peer_id == pid)
                                                            .map(|c| c.title.clone())
                                                            .unwrap_or_else(|| format!("Chat {pid}"));
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(name)
                                                                    .size(12.0)
                                                                    .color(pal.text_secondary),
                                                            );
                                                            if ui.small_button("Restore Ghost").clicked() {
                                                                remove_override = Some(pid);
                                                            }
                                                        });
                                                    }
                                                    if let Some(pid) = remove_override {
                                                        self.config
                                                            .ghost
                                                            .per_chat_ghost_disabled
                                                            .remove(&pid);
                                                        config_changed = true;
                                                    }
                                                });
                                        }

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        Frame::new()
                                            .inner_margin(Margin::symmetric(20, 14))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Local redb Archive: {} messages · {} deleted saved · {} edited",
                                                        self.stats_total,
                                                        self.stats_deleted,
                                                        self.stats_edited
                                                    ))
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Path: {}",
                                                        self.data_dir.display()
                                                    ))
                                                    .size(11.0)
                                                    .color(pal.text_secondary),
                                                );
                                                ui.add_space(8.0);
                                                if ui.button(tr.open_data_folder).clicked() {
                                                    open_path_in_os(&self.data_dir);
                                                }
                                            });
                                    }

                                    SettingsPage::ForensicFeed => {
                                        let mut jump_req: Option<(i64, i32)> = None;
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(16, 10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .selectable_label(
                                                            self.forensic_filter == 0,
                                                            "All",
                                                        )
                                                        .clicked()
                                                    {
                                                        self.forensic_filter = 0;
                                                    }
                                                    if ui
                                                        .selectable_label(
                                                            self.forensic_filter == 1,
                                                            format!(
                                                                "Deleted ({})",
                                                                self.stats_deleted
                                                            ),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.forensic_filter = 1;
                                                    }
                                                    if ui
                                                        .selectable_label(
                                                            self.forensic_filter == 2,
                                                            format!(
                                                                "Edited ({})",
                                                                self.stats_edited
                                                            ),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.forensic_filter = 2;
                                                    }
                                                });
                                                ui.add_space(6.0);
                                                Frame::new()
                                                    .fill(pal.search_fill)
                                                    .corner_radius(CornerRadius::same(10))
                                                    .inner_margin(Margin::symmetric(10, 5))
                                                    .show(ui, |ui| {
                                                        ui.add(
                                                            TextEdit::singleline(
                                                                &mut self.forensic_search,
                                                            )
                                                            .frame(Frame::NONE)
                                                            .hint_text("Filter deleted/edited messages...")
                                                            .desired_width(f32::INFINITY),
                                                        );
                                                    });
                                                ui.add_space(8.0);

                                                let fq = self.forensic_search.trim().to_lowercase();
                                                let events = self
                                                    .store
                                                    .list_forensic_messages()
                                                    .unwrap_or_default();
                                                let mut shown = 0usize;
                                                for (cid, chat_title, msg) in events {
                                                    if self.forensic_filter == 1 && !msg.is_deleted {
                                                        continue;
                                                    }
                                                    if self.forensic_filter == 2
                                                        && msg.edit_history.is_empty()
                                                    {
                                                        continue;
                                                    }
                                                    if !fq.is_empty()
                                                        && !chat_title.to_lowercase().contains(&fq)
                                                        && !msg.text.to_lowercase().contains(&fq)
                                                        && !msg
                                                            .sender_name
                                                            .to_lowercase()
                                                            .contains(&fq)
                                                        && !msg.edit_history.iter().any(|r| {
                                                            r.previous_text
                                                                .to_lowercase()
                                                                .contains(&fq)
                                                        })
                                                    {
                                                        continue;
                                                    }
                                                    shown += 1;
                                                    Frame::new()
                                                        .fill(if msg.is_deleted {
                                                            pal.bubble_deleted
                                                        } else {
                                                            pal.search_fill
                                                        })
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(10, 7))
                                                        .show(ui, |ui| {
                                                            ui.set_width(modal_w - 52.0);
                                                            ui.horizontal(|ui| {
                                                                ui.label(
                                                                    RichText::new(truncate_str(
                                                                        &chat_title,
                                                                        22,
                                                                    ))
                                                                    .size(12.0)
                                                                    .strong()
                                                                    .color(pal.accent),
                                                                );
                                                                if msg.is_deleted {
                                                                    ui.label(
                                                                        RichText::new("DELETED")
                                                                            .size(10.0)
                                                                            .strong()
                                                                            .color(Color32::from_rgb(
                                                                                245, 98, 114,
                                                                            )),
                                                                    );
                                                                }
                                                                if !msg.edit_history.is_empty() {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "EDITED ({})",
                                                                            msg.edit_history.len()
                                                                        ))
                                                                        .size(10.0)
                                                                        .strong()
                                                                        .color(Color32::from_rgb(
                                                                            245, 185, 66,
                                                                        )),
                                                                    );
                                                                }
                                                                ui.with_layout(
                                                                    Layout::right_to_left(
                                                                        Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        if ui
                                                                            .small_button("Jump →")
                                                                            .clicked()
                                                                        {
                                                                            jump_req = Some((
                                                                                cid,
                                                                                msg.msg_id,
                                                                            ));
                                                                        }
                                                                    },
                                                                );
                                                            });
                                                            ui.label(
                                                                RichText::new(format!(
                                                                    "{} · {}",
                                                                    msg.sender_name,
                                                                    format_time_full(
                                                                        msg.deleted_at
                                                                            .or_else(|| {
                                                                                msg.edit_history
                                                                                    .last()
                                                                                    .map(|r| {
                                                                                        r.edited_at
                                                                                    })
                                                                            })
                                                                            .unwrap_or(
                                                                                msg.timestamp
                                                                            )
                                                                    )
                                                                ))
                                                                .size(10.5)
                                                                .color(pal.text_secondary),
                                                            );
                                                            if let Some(first_rev) =
                                                                msg.edit_history.first()
                                                            {
                                                                let job = build_diff_layout_job(
                                                                    &first_rev.previous_text,
                                                                    &msg.text,
                                                                    pal.text_primary,
                                                                    modal_w - 72.0,
                                                                );
                                                                ui.add(
                                                                    egui::Label::new(job).wrap(),
                                                                );
                                                            } else {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        RichText::new(
                                                                            truncate_str(
                                                                                &msg.text, 180,
                                                                            ),
                                                                        )
                                                                        .size(12.0)
                                                                        .color(pal.text_primary),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            }
                                                        });
                                                    ui.add_space(6.0);
                                                    if shown >= 50 {
                                                        break;
                                                    }
                                                }
                                                if shown == 0 {
                                                    ui.label(
                                                        RichText::new("No matching deleted or edited messages found.")
                                                            .size(12.5)
                                                            .color(pal.text_secondary),
                                                    );
                                                }
                                            });
                                        if let Some((cid, mid)) = jump_req {
                                            let now_sec = ui.input(|i| i.time);
                                            self.active_modal = ActiveModal::None;
                                            self.jump_to_message(cid, mid, now_sec);
                                        }
                                    }

                                    SettingsPage::AdFilters => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            "Hide messages matching regex rules",
                                            &mut self.config.ad_filter_enabled,
                                            pal,
                                        );
                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(18, 12))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("Active Regex Rules (click × to remove):")
                                                        .size(12.2)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                ui.add_space(6.0);
                                                let mut remove_idx = None;
                                                for (i, pat) in
                                                    self.config.ad_filter_patterns.iter().enumerate()
                                                {
                                                    let valid = Regex::new(pat).is_ok();
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(pat)
                                                                .font(FontId::monospace(11.5))
                                                                .color(if valid {
                                                                    pal.accent
                                                                } else {
                                                                    Color32::from_rgb(239, 91, 91)
                                                                }),
                                                        );
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                if ui.small_button("×").clicked() {
                                                                    remove_idx = Some(i);
                                                                }
                                                            },
                                                        );
                                                    });
                                                }
                                                if let Some(i) = remove_idx {
                                                    self.config.ad_filter_patterns.remove(i);
                                                    config_changed = true;
                                                }
                                                ui.add_space(10.0);
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        TextEdit::singleline(
                                                            &mut self.new_ad_pattern,
                                                        )
                                                        .hint_text("e.g. (?i)(promo|casino|erid:)")
                                                        .desired_width(240.0),
                                                    );
                                                    if ui.button("Add Rule").clicked() {
                                                        let pat =
                                                            self.new_ad_pattern.trim().to_string();
                                                        if !pat.is_empty() {
                                                            if Regex::new(&pat).is_ok() {
                                                                self.config
                                                                    .ad_filter_patterns
                                                                    .push(pat);
                                                                self.new_ad_pattern.clear();
                                                                config_changed = true;
                                                            } else {
                                                                self.toast = Some((
                                                                    "Invalid regex syntax.".into(),
                                                                    true,
                                                                ));
                                                            }
                                                        }
                                                    }
                                                });
                                            });
                                    }

                                    SettingsPage::Proxy => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            "Connect via SOCKS5 Proxy",
                                            &mut self.config.proxy.enabled,
                                            pal,
                                        );
                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(18, 12))
                                            .show(ui, |ui| {
                                                egui::Grid::new("tg_proxy_grid")
                                                    .num_columns(2)
                                                    .spacing([10.0, 8.0])
                                                    .show(ui, |ui| {
                                                        ui.label("Host:");
                                                        if ui
                                                            .add(
                                                                TextEdit::singleline(
                                                                    &mut self.config.proxy.host,
                                                                )
                                                                .hint_text("127.0.0.1")
                                                                .desired_width(220.0),
                                                            )
                                                            .changed()
                                                        {
                                                            config_changed = true;
                                                        }
                                                        ui.end_row();
                                                        ui.label("Port:");
                                                        if ui
                                                            .add(
                                                                TextEdit::singleline(
                                                                    &mut self.proxy_port_str,
                                                                )
                                                                .hint_text("1080")
                                                                .desired_width(100.0),
                                                            )
                                                            .changed()
                                                        {
                                                            if let Ok(p) =
                                                                self.proxy_port_str.trim().parse::<u16>()
                                                            {
                                                                self.config.proxy.port = p;
                                                                config_changed = true;
                                                            }
                                                        }
                                                        ui.end_row();
                                                        ui.label("Username:");
                                                        if ui
                                                            .add(
                                                                TextEdit::singleline(
                                                                    &mut self.config.proxy.username,
                                                                )
                                                                .hint_text("(optional)")
                                                                .desired_width(220.0),
                                                            )
                                                            .changed()
                                                        {
                                                            config_changed = true;
                                                        }
                                                        ui.end_row();
                                                        ui.label("Password:");
                                                        if ui
                                                            .add(
                                                                TextEdit::singleline(
                                                                    &mut self.config.proxy.password,
                                                                )
                                                                .password(true)
                                                                .hint_text("(optional)")
                                                                .desired_width(220.0),
                                                            )
                                                            .changed()
                                                        {
                                                            config_changed = true;
                                                        }
                                                        ui.end_row();
                                                    });
                                                ui.add_space(10.0);
                                                let eff = self
                                                    .config
                                                    .proxy
                                                    .to_socks5_url()
                                                    .unwrap_or_else(|| "Direct MTProto connection".into());
                                                ui.label(
                                                    RichText::new(format!("Active route: {eff}"))
                                                        .size(11.5)
                                                        .color(pal.accent),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new("Applies automatically on next connection / QR login.")
                                                        .size(11.0)
                                                        .color(pal.text_secondary),
                                                );
                                            });
                                    }

                                    SettingsPage::Passcode => {
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(18, 12))
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(
                                                            "Protect OnRustGram with a local passcode (Argon2id + ChaCha20-Poly1305). Your Telegram session stays encrypted on disk at all times, never in plaintext.",
                                                        )
                                                        .size(12.2)
                                                        .color(pal.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(10.0);
                                                if self.config.has_passcode() {
                                                    ui.label(
                                                        RichText::new("🔒 Passcode lock is ACTIVE (Argon2id)")
                                                            .size(13.0)
                                                            .strong()
                                                            .color(Color32::from_rgb(90, 210, 128)),
                                                    );
                                                    ui.add_space(8.0);
                                                    ui.label(
                                                        RichText::new(tr.auto_lock_label)
                                                            .size(12.0)
                                                            .color(pal.text_secondary),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        for (mins, lbl) in [
                                                            (0u32, tr.off_label),
                                                            (1, "1m"),
                                                            (5, "5m"),
                                                            (15, "15m"),
                                                            (30, "30m"),
                                                        ] {
                                                            let active =
                                                                self.config.auto_lock_minutes == mins;
                                                            if ui
                                                                .selectable_label(active, lbl)
                                                                .clicked()
                                                                && !active
                                                            {
                                                                self.config.auto_lock_minutes = mins;
                                                                config_changed = true;
                                                            }
                                                        }
                                                    });
                                                    ui.add_space(10.0);
                                                    ui.horizontal(|ui| {
                                                        if ui.button("Lock Now (Ctrl+L)").clicked()
                                                        {
                                                            self.lock_app_now();
                                                        }
                                                        if ui
                                                            .button(
                                                                RichText::new("Disable Passcode")
                                                                    .color(Color32::from_rgb(
                                                                        239, 91, 91,
                                                                    )),
                                                            )
                                                            .clicked()
                                                        {
                                                            self.clear_passcode();
                                                        }
                                                    });
                                                } else {
                                                    ui.label("New passcode (4+ chars):");
                                                    ui.add(
                                                        TextEdit::singleline(
                                                            &mut self.passcode_new_input,
                                                        )
                                                        .password(true)
                                                        .desired_width(240.0),
                                                    );
                                                    ui.add_space(6.0);
                                                    ui.label("Confirm passcode:");
                                                    ui.add(
                                                        TextEdit::singleline(
                                                            &mut self.passcode_confirm_input,
                                                        )
                                                        .password(true)
                                                        .desired_width(240.0),
                                                    );
                                                    ui.add_space(10.0);
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(
                                                                    "Enable Passcode & Encryption",
                                                                )
                                                                .color(Color32::WHITE),
                                                            )
                                                            .fill(pal.switch_on),
                                                        )
                                                        .clicked()
                                                    {
                                                        let p1 = self
                                                            .passcode_new_input
                                                            .trim()
                                                            .to_string();
                                                        let p2 = self
                                                            .passcode_confirm_input
                                                            .trim()
                                                            .to_string();
                                                        if p1.len() < 4 {
                                                            self.toast = Some((
                                                                "Passcode must be at least 4 characters.".into(),
                                                                true,
                                                            ));
                                                        } else if p1 != p2 {
                                                            self.toast = Some((
                                                                "Passcodes do not match.".into(),
                                                                true,
                                                            ));
                                                        } else {
                                                            self.passcode_new_input.clear();
                                                            self.passcode_confirm_input.clear();
                                                            self.set_new_passcode(&p1);
                                                        }
                                                    }
                                                }
                                            });
                                    }

                                    SettingsPage::ActiveSessions => {
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(18, 12))
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(tr.active_sessions_hint)
                                                            .size(12.0)
                                                            .color(pal.text_secondary),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(8.0);
                                                ui.horizontal(|ui| {
                                                    if ui.button("↻ Refresh").clicked()
                                                        && matches!(
                                                            self.auth_stage,
                                                            AuthStage::Authorized { .. }
                                                        )
                                                    {
                                                        let _ = self
                                                            .cmd_tx
                                                            .send(BackendCommand::LoadActiveSessions);
                                                    }
                                                    if self.active_sessions.len() > 1
                                                        && ui
                                                            .button(
                                                                RichText::new(
                                                                    tr.terminate_all_other,
                                                                )
                                                                .color(Color32::from_rgb(
                                                                    239, 91, 91,
                                                                )),
                                                            )
                                                            .clicked()
                                                    {
                                                        let _ = self.cmd_tx.send(
                                                            BackendCommand::TerminateOtherSessions,
                                                        );
                                                    }
                                                });
                                                ui.add_space(10.0);
                                                if !matches!(
                                                    self.auth_stage,
                                                    AuthStage::Authorized { .. }
                                                ) {
                                                    ui.label(
                                                        RichText::new(
                                                            "Sign in to Telegram to view your active devices.",
                                                        )
                                                        .size(12.5)
                                                        .color(pal.text_secondary),
                                                    );
                                                } else if self.active_sessions.is_empty() {
                                                    ui.label(
                                                        RichText::new("Loading active sessions...")
                                                            .size(12.5)
                                                            .color(pal.text_secondary),
                                                    );
                                                } else {
                                                    let mut terminate_hash: Option<i64> = None;
                                                    for sess in &self.active_sessions {
                                                        Frame::new()
                                                            .fill(pal.search_fill)
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(Margin::symmetric(12, 8))
                                                            .show(ui, |ui| {
                                                                ui.set_width(modal_w - 60.0);
                                                                ui.horizontal(|ui| {
                                                                    ui.vertical(|ui| {
                                                                        ui.spacing_mut()
                                                                            .item_spacing
                                                                            .y = 2.0;
                                                                        ui.horizontal(|ui| {
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    &sess.device_model,
                                                                                )
                                                                                .size(13.0)
                                                                                .strong()
                                                                                .color(
                                                                                    pal.text_primary,
                                                                                ),
                                                                            );
                                                                            if sess.current {
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        format!(
                                                                                            "· {}",
                                                                                            tr.current_session_badge
                                                                                        ),
                                                                                    )
                                                                                    .size(11.0)
                                                                                    .color(
                                                                                        Color32::from_rgb(
                                                                                            90, 210, 128,
                                                                                        ),
                                                                                    ),
                                                                                );
                                                                            }
                                                                        });
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "{} {} · {} {}",
                                                                                sess.app_name,
                                                                                sess.app_version,
                                                                                sess.platform,
                                                                                sess.system_version
                                                                            ))
                                                                            .size(11.5)
                                                                            .color(
                                                                                pal.text_secondary,
                                                                            ),
                                                                        );
                                                                        let loc = if sess
                                                                            .region
                                                                            .is_empty()
                                                                        {
                                                                            sess.country.clone()
                                                                        } else {
                                                                            format!(
                                                                                "{}, {}",
                                                                                sess.region,
                                                                                sess.country
                                                                            )
                                                                        };
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "{} · {} · {}",
                                                                                sess.ip,
                                                                                loc,
                                                                                format_time_full(
                                                                                    sess.date_active
                                                                                )
                                                                            ))
                                                                            .size(11.0)
                                                                            .color(pal.accent),
                                                                        );
                                                                    });
                                                                    if !sess.current {
                                                                        ui.with_layout(
                                                                            Layout::right_to_left(
                                                                                Align::Center,
                                                                            ),
                                                                            |ui| {
                                                                                if ui
                                                                                    .small_button(
                                                                                        RichText::new(
                                                                                            tr.terminate_session,
                                                                                        )
                                                                                        .color(
                                                                                            Color32::from_rgb(
                                                                                                239,
                                                                                                91,
                                                                                                91,
                                                                                            ),
                                                                                        ),
                                                                                    )
                                                                                    .clicked()
                                                                                {
                                                                                    terminate_hash =
                                                                                        Some(sess.hash);
                                                                                }
                                                                            },
                                                                        );
                                                                    }
                                                                });
                                                            });
                                                        ui.add_space(6.0);
                                                    }
                                                    if let Some(h) = terminate_hash {
                                                        let _ = self.cmd_tx.send(
                                                            BackendCommand::TerminateSession {
                                                                hash: h,
                                                            },
                                                        );
                                                    }
                                                }
                                            });
                                    }

                                    SettingsPage::Language => {
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(18, 12))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(tr.language_hint)
                                                        .size(12.0)
                                                        .color(pal.text_secondary),
                                                );
                                                ui.add_space(10.0);
                                                for (lang, native, sub) in [
                                                    (UiLanguage::English, "English", "English"),
                                                    (UiLanguage::Russian, "Русский", "Russian"),
                                                ] {
                                                    let selected = self.config.language == lang;
                                                    let (r, resp) = ui.allocate_exact_size(
                                                        Vec2::new(modal_w - 40.0, 50.0),
                                                        Sense::click(),
                                                    );
                                                    let bg = if selected {
                                                        Color32::from_rgba_unmultiplied(
                                                            82, 136, 193, 45,
                                                        )
                                                    } else if resp.hovered() {
                                                        pal.hover_row
                                                    } else {
                                                        pal.search_fill
                                                    };
                                                    ui.painter().rect_filled(
                                                        r,
                                                        CornerRadius::same(8),
                                                        bg,
                                                    );
                                                    ui.painter().text(
                                                        pos2(r.left() + 14.0, r.top() + 15.0),
                                                        Align2::LEFT_CENTER,
                                                        native,
                                                        FontId::proportional(14.0),
                                                        pal.text_primary,
                                                    );
                                                    ui.painter().text(
                                                        pos2(r.left() + 14.0, r.top() + 34.0),
                                                        Align2::LEFT_CENTER,
                                                        sub,
                                                        FontId::proportional(11.5),
                                                        pal.text_secondary,
                                                    );
                                                    if selected {
                                                        ui.painter().text(
                                                            pos2(r.right() - 16.0, r.center().y),
                                                            Align2::RIGHT_CENTER,
                                                            "✓",
                                                            FontId::proportional(16.0),
                                                            pal.accent,
                                                        );
                                                    }
                                                    if resp.clicked() && !selected {
                                                        self.config.language = lang;
                                                        config_changed = true;
                                                    }
                                                    ui.add_space(6.0);
                                                }
                                            });
                                    }

                                    SettingsPage::Notifications => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Bell,
                                            tr.enable_notifications,
                                            &mut self.config.notifications_enabled,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Speaker,
                                            tr.notification_sounds,
                                            &mut self.config.notification_sounds,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.minimize_to_tray,
                                            &mut self.config.minimize_to_tray,
                                            pal,
                                        );
                                        if drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Star,
                                            tr.launch_on_startup,
                                            &mut self.config.launch_on_startup,
                                            pal,
                                        ) {
                                            match autostart::set_autostart(
                                                self.config.launch_on_startup,
                                            ) {
                                                Ok(()) => {
                                                    config_changed = true;
                                                    self.show_toast(
                                                        if self.config.launch_on_startup {
                                                            "Autostart enabled."
                                                        } else {
                                                            "Autostart disabled."
                                                        },
                                                        false,
                                                    );
                                                }
                                                Err(err) => {
                                                    self.config.launch_on_startup =
                                                        !self.config.launch_on_startup;
                                                    self.show_toast(
                                                        format!("Autostart error: {err}"),
                                                        true,
                                                    );
                                                }
                                            }
                                        }
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.mute_archived,
                                            &mut self.config.mute_archived,
                                            pal,
                                        );
                                        ui.add_space(10.0);
                                    }

                                    SettingsPage::ChatSettings => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Moon,
                                            tr.night_mode,
                                            &mut self.config.night_mode,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Calendar,
                                            tr.show_seconds,
                                            &mut self.config.show_seconds_in_time,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::ChatBubble,
                                            tr.compact_bubbles,
                                            &mut self.config.compact_bubbles,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Download,
                                            tr.auto_download_photos,
                                            &mut self.config.auto_download_photos,
                                            pal,
                                        );
                                        ui.add_space(10.0);
                                    }

                                    SettingsPage::ChatFolders => {
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Folder,
                                            tr.show_folder_tabs,
                                            &mut self.config.show_folder_tabs,
                                            pal,
                                        );
                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);
                                        let arch_n = self
                                            .chats
                                            .iter()
                                            .filter(|c| c.is_archived())
                                            .count()
                                            .to_string();
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            tr.archived_chats,
                                            Some(&arch_n),
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.viewing_archive = true;
                                            self.active_modal = ActiveModal::None;
                                        }
                                        let cf_count = self.custom_folders.len().to_string();
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Folder,
                                            tr.sync_custom_folders,
                                            Some(&cf_count),
                                            pal.accent,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            let _ = self
                                                .cmd_tx
                                                .send(BackendCommand::LoadDialogFilters);
                                            self.show_toast(
                                                "Requested custom folders from Telegram.",
                                                false,
                                            );
                                        }
                                        ui.add_space(10.0);
                                    }

                                    SettingsPage::About => {
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(22, 16))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "OnRustGram v1.2.1 ({} / {})",
                                                        std::env::consts::OS,
                                                        std::env::consts::ARCH
                                                    ))
                                                    .size(16.0)
                                                    .strong()
                                                    .color(pal.text_primary),
                                                );
                                                ui.add_space(6.0);
                                                ui.label(
                                                    RichText::new(
                                                        "Pure-Rust cross-platform desktop Telegram client built with grammers (MTProto), redb (ACID archive), rfd, image, and egui/eframe.",
                                                    )
                                                    .size(12.8)
                                                    .color(pal.text_secondary),
                                                );
                                                ui.add_space(8.0);
                                                ui.label(
                                                    RichText::new(
                                                        "License: GNU General Public License v3.0 (GPL-3.0-or-later).",
                                                    )
                                                    .size(12.2)
                                                    .color(pal.accent),
                                                );
                                                ui.add_space(8.0);
                                                ui.horizontal(|ui| {
                                                    ui.hyperlink_to(
                                                        RichText::new("GitHub ↗")
                                                            .size(12.5)
                                                            .color(pal.accent),
                                                        "https://github.com/HanoiClown/OnRustGram",
                                                    );
                                                    ui.label(
                                                        RichText::new("·")
                                                            .color(pal.text_secondary),
                                                    );
                                                    ui.hyperlink_to(
                                                        RichText::new("Releases ↗")
                                                            .size(12.5)
                                                            .color(pal.accent),
                                                        "https://github.com/HanoiClown/OnRustGram/releases",
                                                    );
                                                });
                                                ui.add_space(12.0);
                                                ui.label(
                                                    RichText::new(tr.shortcuts_title)
                                                        .size(13.0)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                ui.add_space(4.0);
                                                let mod_k = if cfg!(target_os = "macos") {
                                                    "Cmd"
                                                } else {
                                                    "Ctrl"
                                                };
                                                let shortcuts = [
                                                    (format!("{mod_k}+K / F"), "Search chats & @username"),
                                                    ("Enter / Shift+Enter".into(), "Send / New line"),
                                                    ("↑ (empty box)".into(), "Edit last sent message"),
                                                    ("Alt+↑ / Alt+↓".into(), "Switch chats"),
                                                    (format!("{mod_k}+1..5"), "Switch folder tabs"),
                                                    (format!("{mod_k}+V"), "Paste clipboard image"),
                                                    (format!("{mod_k}+Shift+S"), "Toggle Streamer Mode"),
                                                    (format!("{mod_k}+L"), "Lock app with passcode"),
                                                    (format!("{mod_k}+W / Q"), "Hide to tray / Quit"),
                                                ];
                                                for (k, desc) in shortcuts {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(k)
                                                                .monospace()
                                                                .size(11.5)
                                                                .color(pal.accent),
                                                        );
                                                        ui.label(
                                                            RichText::new(desc)
                                                                .size(11.5)
                                                                .color(pal.text_secondary),
                                                        );
                                                    });
                                                }
                                            });
                                    }
                                }
                            });
                    });
            });

        if config_changed {
            self.persist_config(ctx);
        }
    }

    // ─── Screenshot 4: My Profile Modal ─────────────────────────────────────────

    fn render_profile_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 396.0;
        let max_h = (ctx.content_rect().height() - 68.0).clamp(400.0, 680.0);
        let (acc_name, acc_user, acc_phone, acc_id, dc_id) = self.current_account_display();
        let self_av = self
            .my_profile
            .avatar_path
            .clone()
            .and_then(|p| self.get_or_load_avatar_texture(ctx, &p));
        let mut config_changed = false;
        let mut save_profile_live = false;

        Area::new(Id::unique("tg_profile_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .stroke(Stroke::new(1.0, pal.hairline))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(max_h);

                        // Top header row — wrapped inside ui.horizontal so right_to_left NEVER stretches vertically!
                        Frame::new()
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr.my_profile)
                                            .size(15.5)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Close,
                                            26.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        )
                                        .clicked()
                                        {
                                            self.editing_bio = false;
                                            self.active_modal = ActiveModal::None;
                                        }
                                        if icon_button(
                                            ui,
                                            Icon::Pencil,
                                            26.0,
                                            if self.editing_bio {
                                                pal.accent
                                            } else {
                                                pal.icon_muted
                                            },
                                            pal.text_primary,
                                        )
                                        .on_hover_text(tr.edit_profile_btn)
                                        .clicked()
                                        {
                                            self.editing_bio = !self.editing_bio;
                                            if self.editing_bio {
                                                if !self.my_profile.first_name.is_empty()
                                                    || !self.my_profile.last_name.is_empty()
                                                {
                                                    self.profile_edit_first =
                                                        self.my_profile.first_name.clone();
                                                    self.profile_edit_last =
                                                        self.my_profile.last_name.clone();
                                                } else {
                                                    let mut parts = acc_name.splitn(2, ' ');
                                                    self.profile_edit_first =
                                                        parts.next().unwrap_or("").to_string();
                                                    self.profile_edit_last =
                                                        parts.next().unwrap_or("").to_string();
                                                }
                                                self.profile_edit_bio =
                                                    if !self.my_profile.bio.is_empty() {
                                                        self.my_profile.bio.clone()
                                                    } else {
                                                        self.config.bio.clone()
                                                    };
                                                self.profile_edit_username =
                                                    if !self.my_profile.username.is_empty() {
                                                        self.my_profile.username.clone()
                                                    } else {
                                                        acc_user
                                                            .trim_start_matches('@')
                                                            .to_string()
                                                    };
                                            }
                                        }
                                    });
                                });
                            });

                        ScrollArea::vertical()
                            .id_salt("tg_profile_scroll")
                            .max_height((max_h - 54.0).max(280.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                // Centered 84px circular avatar (real Telegram photo or colored initials) + name + status
                                Frame::new()
                                    .inner_margin(Margin::symmetric(16, 6))
                                    .show(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            let (av, _) = ui.allocate_exact_size(
                                                Vec2::splat(84.0),
                                                Sense::hover(),
                                            );
                                            if let Some(tex) = self_av
                                                .as_ref()
                                                .filter(|_| !self.config.streamer_mode)
                                            {
                                                ui.painter().image(
                                                    tex.id(),
                                                    av,
                                                    Rect::from_min_max(
                                                        pos2(0.0, 0.0),
                                                        pos2(1.0, 1.0),
                                                    ),
                                                    Color32::WHITE,
                                                );
                                            } else {
                                                ui.painter().circle_filled(
                                                    av.center(),
                                                    42.0,
                                                    avatar_color_for(acc_id),
                                                );
                                                ui.painter().text(
                                                    av.center(),
                                                    Align2::CENTER_CENTER,
                                                    initials_for(&acc_name),
                                                    FontId::proportional(26.0),
                                                    Color32::WHITE,
                                                );
                                            }
                                            ui.add_space(10.0);
                                            ui.label(
                                                RichText::new(&acc_name)
                                                    .size(16.5)
                                                    .strong()
                                                    .color(pal.text_primary),
                                            );
                                            ui.label(
                                                RichText::new(if self.config.ghost.ghost_mode {
                                                    tr.ghost_offline
                                                } else {
                                                    tr.online
                                                })
                                                .size(12.5)
                                                .color(pal.accent),
                                            );
                                        });
                                        ui.add_space(6.0);
                                    });

                                // Privacy status band
                                Frame::new()
                                    .fill(pal.info_band)
                                    .inner_margin(Margin::symmetric(16, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(modal_w - 32.0);
                                        ui.horizontal(|ui| {
                                            let (ic, _) = ui.allocate_exact_size(
                                                Vec2::splat(28.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                ic,
                                                CornerRadius::same(6),
                                                pal.active_row,
                                            );
                                            paint_icon(
                                                ui.painter(),
                                                ic.shrink(5.0),
                                                Icon::ShieldStar,
                                                Color32::WHITE,
                                            );
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.label(
                                                    RichText::new("OnRustGram Privacy Shield")
                                                        .size(13.0)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{}: {} · Anti-Delete: {}",
                                                        tr.ghost_mode,
                                                        if self.config.ghost.ghost_mode {
                                                            tr.on_label
                                                        } else {
                                                            tr.off_label
                                                        },
                                                        if self.config.ghost.save_deleted_messages {
                                                            tr.on_label
                                                        } else {
                                                            tr.off_label
                                                        }
                                                    ))
                                                    .size(11.5)
                                                    .color(pal.text_secondary),
                                                );
                                            });
                                        });
                                    });

                                // Live Editable Profile Form OR Clean Read-Only Info Fields
                                Frame::new()
                                    .inner_margin(Margin::symmetric(22, 14))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 10.0;

                                        if self.editing_bio {
                                            ui.label(
                                                RichText::new(tr.first_name_label)
                                                    .size(11.5)
                                                    .color(pal.accent),
                                            );
                                            ui.add(
                                                TextEdit::singleline(&mut self.profile_edit_first)
                                                    .desired_width(modal_w - 48.0),
                                            );
                                            ui.label(
                                                RichText::new(tr.last_name_label)
                                                    .size(11.5)
                                                    .color(pal.accent),
                                            );
                                            ui.add(
                                                TextEdit::singleline(&mut self.profile_edit_last)
                                                    .desired_width(modal_w - 48.0),
                                            );
                                            ui.label(
                                                RichText::new(tr.bio_label)
                                                    .size(11.5)
                                                    .color(pal.accent),
                                            );
                                            ui.add(
                                                TextEdit::multiline(&mut self.profile_edit_bio)
                                                    .desired_rows(2)
                                                    .desired_width(modal_w - 48.0),
                                            );
                                            ui.label(
                                                RichText::new(tr.username_label)
                                                    .size(11.5)
                                                    .color(pal.accent),
                                            );
                                            ui.add(
                                                TextEdit::singleline(
                                                    &mut self.profile_edit_username,
                                                )
                                                .hint_text("username (without @)")
                                                .desired_width(modal_w - 48.0),
                                            );
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(tr.save_changes)
                                                                .strong()
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(pal.switch_on),
                                                    )
                                                    .clicked()
                                                {
                                                    save_profile_live = true;
                                                }
                                                if ui.button(tr.cancel_btn).clicked() {
                                                    self.editing_bio = false;
                                                }
                                            });
                                        } else {
                                            profile_field(
                                                ui,
                                                &acc_phone,
                                                tr.phone_label,
                                                pal.text_primary,
                                                pal,
                                            );

                                            let display_bio = if !self.my_profile.bio.is_empty() {
                                                self.my_profile.bio.as_str()
                                            } else {
                                                self.config.bio.as_str()
                                            };
                                            profile_field(
                                                ui,
                                                display_bio,
                                                tr.bio_label,
                                                pal.text_primary,
                                                pal,
                                            );

                                            ui.horizontal(|ui| {
                                                profile_field(
                                                    ui,
                                                    &acc_user,
                                                    tr.username_label,
                                                    pal.accent,
                                                    pal,
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if icon_button(
                                                            ui,
                                                            Icon::Qr,
                                                            24.0,
                                                            pal.accent,
                                                            pal.text_primary,
                                                        )
                                                        .clicked()
                                                        {
                                                            self.active_modal =
                                                                ActiveModal::ProfileQr;
                                                        }
                                                    },
                                                );
                                            });

                                            ui.horizontal(|ui| {
                                                profile_field(
                                                    ui,
                                                    &acc_id.to_string(),
                                                    dc_location_label(dc_id),
                                                    pal.accent,
                                                    pal,
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if icon_button(
                                                            ui,
                                                            Icon::Calendar,
                                                            24.0,
                                                            pal.accent,
                                                            pal.text_primary,
                                                        )
                                                        .on_hover_text("Copy User ID")
                                                        .clicked()
                                                        {
                                                            ctx.copy_text(acc_id.to_string());
                                                            self.show_toast(
                                                                format!("Copied User ID {acc_id}."),
                                                                false,
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });

                                recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                let del_label = self.stats_deleted.to_string();
                                if modal_menu_row(
                                    ui,
                                    modal_w,
                                    Icon::ClipboardHistory,
                                    tr.archived_count_label,
                                    Some(&del_label),
                                    pal.accent,
                                    pal,
                                )
                                .clicked()
                                {
                                    self.active_modal =
                                        ActiveModal::Settings(SettingsPage::ForensicFeed);
                                }

                                draw_hairline(ui, modal_w, pal.hairline);

                                Frame::new()
                                    .inner_margin(Margin::symmetric(20, 14))
                                    .show(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new(tr.stories_placeholder)
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                            );
                                        });
                                    });
                            });
                    });
            });

        if save_profile_live {
            self.config.bio = self.profile_edit_bio.clone();
            config_changed = true;
            if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                let _ = self.cmd_tx.send(BackendCommand::UpdateProfile {
                    first_name: self.profile_edit_first.trim().to_string(),
                    last_name: self.profile_edit_last.trim().to_string(),
                    bio: self.profile_edit_bio.trim().to_string(),
                });
                let new_u = self
                    .profile_edit_username
                    .trim()
                    .trim_start_matches('@')
                    .to_string();
                if new_u != self.my_profile.username && !new_u.is_empty() {
                    let _ = self
                        .cmd_tx
                        .send(BackendCommand::UpdateUsername { username: new_u });
                }
            } else {
                self.my_profile.first_name = self.profile_edit_first.trim().to_string();
                self.my_profile.last_name = self.profile_edit_last.trim().to_string();
                self.my_profile.bio = self.profile_edit_bio.trim().to_string();
                self.my_profile.username = self
                    .profile_edit_username
                    .trim()
                    .trim_start_matches('@')
                    .to_string();
                self.show_toast("Profile saved locally.", false);
            }
            self.editing_bio = false;
        }

        if config_changed {
            self.persist_config(ctx);
        }
    }

    // ─── Screenshot 5: Contacts Modal ───────────────────────────────────────────

    fn render_contacts_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 390.0;
        let max_h = (ctx.content_rect().height() - 60.0).clamp(440.0, 680.0);
        let mut open_contact: Option<ContactEntry> = None;

        Area::new(Id::unique("tg_contacts_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(max_h);

                        // Header
                        Frame::new()
                            .inner_margin(Margin::symmetric(20, 14))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr.contacts)
                                            .size(16.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Sort,
                                            24.0,
                                            if self.contacts_sort_alpha {
                                                pal.accent
                                            } else {
                                                pal.icon_muted
                                            },
                                            pal.text_primary,
                                        )
                                        .on_hover_text(if self.contacts_sort_alpha {
                                            "Sorted A-Z (click for Online first)"
                                        } else {
                                            "Sorted by Online (click for A-Z)"
                                        })
                                        .clicked()
                                        {
                                            self.contacts_sort_alpha = !self.contacts_sort_alpha;
                                        }
                                    });
                                });
                            });

                        // Search row
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (sr, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    paint_icon(ui.painter(), sr, Icon::Search, pal.icon_muted);
                                    ui.add_space(6.0);
                                    ui.add(
                                        TextEdit::singleline(&mut self.contacts_search)
                                            .frame(Frame::NONE)
                                            .hint_text(
                                                RichText::new(tr.search).color(pal.text_secondary),
                                            )
                                            .desired_width(f32::INFINITY),
                                    );
                                });
                            });

                        draw_hairline(ui, modal_w, pal.hairline);

                        let q = self.contacts_search.trim().to_lowercase();
                        let mut list: Vec<ContactEntry> = self
                            .contacts
                            .iter()
                            .filter(|c| {
                                q.is_empty()
                                    || c.name.to_lowercase().contains(&q)
                                    || c.username
                                        .as_deref()
                                        .unwrap_or("")
                                        .to_lowercase()
                                        .contains(&q)
                            })
                            .cloned()
                            .collect();
                        if self.contacts_sort_alpha {
                            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                        } else {
                            list.sort_by(|a, b| {
                                b.is_online
                                    .cmp(&a.is_online)
                                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                            });
                        }

                        ScrollArea::vertical()
                            .id_salt("tg_contacts_scroll")
                            .max_height((max_h - 148.0).max(200.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for contact in list {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(modal_w, 54.0),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::ZERO,
                                            pal.hover_row,
                                        );
                                    }
                                    let av = pos2(rect.left() + 36.0, rect.center().y);
                                    ui.painter().circle_filled(
                                        av,
                                        19.0,
                                        avatar_color_for(contact.peer_id),
                                    );
                                    ui.painter().text(
                                        av,
                                        Align2::CENTER_CENTER,
                                        initials_for(&contact.name),
                                        FontId::proportional(13.0),
                                        Color32::WHITE,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 68.0, rect.top() + 10.0),
                                        Align2::LEFT_TOP,
                                        &contact.name,
                                        FontId::proportional(13.8),
                                        pal.text_primary,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 68.0, rect.top() + 30.0),
                                        Align2::LEFT_TOP,
                                        &contact.status_text,
                                        FontId::proportional(12.0),
                                        if contact.is_online {
                                            pal.accent
                                        } else {
                                            pal.text_secondary
                                        },
                                    );
                                    if contact.mutual {
                                        paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(
                                                pos2(rect.right() - 26.0, rect.center().y),
                                                Vec2::splat(16.0),
                                            ),
                                            Icon::MutualArrows,
                                            pal.icon_muted,
                                        );
                                    }
                                    if resp.clicked() {
                                        open_contact = Some(contact);
                                    }
                                }
                            });

                        draw_hairline(ui, modal_w, pal.hairline);

                        // Footer bar: Add Contact (left), Close (right)
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr.add_contact)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(pal.accent),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.new_contact_first.clear();
                                        self.new_contact_last.clear();
                                        self.new_contact_phone.clear();
                                        self.active_modal = ActiveModal::AddContact;
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr.close)
                                                        .size(13.5)
                                                        .strong()
                                                        .color(pal.accent),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.active_modal = ActiveModal::None;
                                        }
                                    });
                                });
                            });
                    });
            });

        if let Some(contact) = open_contact {
            self.active_modal = ActiveModal::None;
            self.open_or_create_contact_chat(&contact);
        }
    }

    // ─── Screenshot 6: Calls Modal ──────────────────────────────────────────────

    fn render_calls_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 390.0;
        let max_h = (ctx.content_rect().height() - 60.0).clamp(440.0, 680.0);

        Area::new(Id::unique("tg_calls_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(max_h);

                        // Header
                        Frame::new()
                            .inner_margin(Margin::symmetric(20, 14))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(tr.calls)
                                            .size(16.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = icon_button(
                                            ui,
                                            Icon::DotsVertical,
                                            24.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        );
                                    });
                                });
                            });

                        // "New Call" blue link row
                        if modal_menu_row(
                            ui,
                            modal_w,
                            Icon::Link,
                            tr.new_call,
                            None,
                            pal.accent,
                            pal,
                        )
                        .clicked()
                        {
                            self.toast = Some((
                                "VoIP calls require Telegram WebRTC (tg_owt); call history is synced here.".into(),
                                false,
                            ));
                        }

                        // Info banner (exact Screenshot 6!)
                        Frame::new()
                            .fill(pal.info_band)
                            .inner_margin(Margin::symmetric(20, 10))
                            .show(ui, |ui| {
                                ui.set_width(modal_w - 40.0);
                                ui.label(
                                    RichText::new(tr.call_participants_hint)
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                );
                            });

                        // Call log list
                        let calls = self.calls.clone();
                        ScrollArea::vertical()
                            .id_salt("tg_calls_scroll")
                            .max_height((max_h - 190.0).max(180.0))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for call in calls {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(modal_w, 56.0),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::ZERO,
                                            pal.hover_row,
                                        );
                                    }
                                    let av = pos2(rect.left() + 36.0, rect.center().y);
                                    ui.painter().circle_filled(
                                        av,
                                        19.0,
                                        avatar_color_for(call.peer_id),
                                    );
                                    ui.painter().text(
                                        av,
                                        Align2::CENTER_CENTER,
                                        initials_for(&call.name),
                                        FontId::proportional(13.0),
                                        Color32::WHITE,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 68.0, rect.top() + 11.0),
                                        Align2::LEFT_TOP,
                                        &call.name,
                                        FontId::proportional(13.8),
                                        pal.text_primary,
                                    );

                                    // Directional arrow + date
                                    let arrow_rect = Rect::from_min_size(
                                        pos2(rect.left() + 68.0, rect.top() + 33.0),
                                        Vec2::splat(13.0),
                                    );
                                    paint_call_arrow(
                                        ui.painter(),
                                        arrow_rect,
                                        call.outgoing,
                                        call.missed,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 85.0, rect.top() + 32.0),
                                        Align2::LEFT_TOP,
                                        &call.when_label,
                                        FontId::proportional(12.0),
                                        pal.text_secondary,
                                    );

                                    // Right-side phone handset icon
                                    paint_icon(
                                        ui.painter(),
                                        Rect::from_center_size(
                                            pos2(rect.right() - 28.0, rect.center().y),
                                            Vec2::splat(18.0),
                                        ),
                                        Icon::Phone,
                                        pal.icon_muted,
                                    );
                                    if resp.clicked() {
                                        if let Some(chat) = self
                                            .chats
                                            .iter()
                                            .find(|c| c.peer_id == call.peer_id)
                                            .cloned()
                                        {
                                            self.active_modal = ActiveModal::None;
                                            self.select_chat(chat);
                                        }
                                    }
                                }
                            });

                        draw_hairline(ui, modal_w, pal.hairline);

                        // Close button bottom-right
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr.close)
                                                        .size(13.5)
                                                        .strong()
                                                        .color(pal.accent),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.active_modal = ActiveModal::None;
                                        }
                                    });
                                });
                            });
                    });
            });
    }

    // ─── Telegram MTProto Sign-In Modal (QR Code Primary + Clean Phone Login) ──

    fn render_auth_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 420.0;

        Area::new(Id::unique("tg_auth_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(24, 18))
                    .show(ui, |ui| {
                        ui.set_width(modal_w - 48.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("OnRustGram")
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(10.0);

                        // In-modal error banner (word-wrapped cleanly inside the card)
                        if let Some(err_msg) = self.auth_error.clone() {
                            Frame::new()
                                .fill(Color32::from_rgb(86, 28, 38))
                                .stroke(Stroke::new(1.0, Color32::from_rgb(184, 62, 78)))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(err_msg)
                                                .size(11.8)
                                                .color(Color32::from_rgb(255, 218, 222)),
                                        )
                                        .wrap(),
                                    );
                                });
                            ui.add_space(10.0);
                        }

                        match self.auth_stage.clone() {
                            AuthStage::Authorized {
                                user_name,
                                username,
                                user_id,
                                ..
                            } => {
                                ui.label(
                                    RichText::new(format!(
                                        "Connected as {user_name} ({}) [ID: {user_id}]",
                                        username
                                            .map(|u| format!("@{u}"))
                                            .unwrap_or_else(|| "no username".into())
                                    ))
                                    .color(pal.accent),
                                );
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Sync Dialogs").clicked() {
                                        let _ = self.cmd_tx.send(BackendCommand::LoadDialogs);
                                    }
                                    if ui.button("Disconnect").clicked() {
                                        let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                                    }
                                    if ui.button("Sign Out").clicked() {
                                        let _ = self.cmd_tx.send(BackendCommand::SignOut);
                                    }
                                });
                            }

                            AuthStage::Connecting(msg) => {
                                ui.vertical_centered(|ui| {
                                    ui.add_space(28.0);
                                    ui.spinner();
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(msg)
                                            .size(13.5)
                                            .color(pal.text_primary),
                                    );
                                    ui.add_space(24.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr.login_by_phone)
                                                    .size(13.0)
                                                    .color(pal.accent),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.auth_use_phone = true;
                                        let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                                    }
                                });
                            }

                            AuthStage::QrReady { login_url, expires } => {
                                ui.vertical_centered(|ui| {
                                    let (qr_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(212.0),
                                        Sense::hover(),
                                    );
                                    paint_qr_code(ui.painter(), qr_rect, &login_url, pal.accent);
                                    ui.add_space(14.0);
                                    ui.label(
                                        RichText::new(tr.qr_login_title)
                                            .size(16.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    let remaining = (expires as i64 - now_unix()).max(0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Auto-refreshing token ({remaining}s)"
                                        ))
                                        .size(11.0)
                                        .color(pal.text_secondary),
                                    );
                                });
                                ui.add_space(10.0);
                                Frame::new()
                                    .fill(pal.info_band)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.spacing_mut().item_spacing.y = 5.0;
                                        for step in [tr.qr_step_1, tr.qr_step_2, tr.qr_step_3] {
                                            ui.label(
                                                RichText::new(step)
                                                    .size(12.5)
                                                    .color(pal.text_primary),
                                            );
                                        }
                                    });
                                ui.add_space(14.0);
                                ui.vertical_centered(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr.login_by_phone)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(pal.accent),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        self.auth_use_phone = true;
                                        let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                                    }
                                });
                            }

                            AuthStage::AwaitingCode { phone } => {
                                ui.label(
                                    RichText::new(format!("Enter Telegram code sent to {phone}:"))
                                        .size(13.5)
                                        .color(pal.text_primary),
                                );
                                ui.add_space(8.0);
                                let resp = ui.add(
                                    TextEdit::singleline(&mut self.code_input)
                                        .hint_text("12345")
                                        .desired_width(f32::INFINITY),
                                );
                                let enter =
                                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Verify Code")
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(pal.switch_on),
                                        )
                                        .clicked()
                                        || enter
                                    {
                                        let code = std::mem::take(&mut self.code_input);
                                        let _ =
                                            self.cmd_tx.send(BackendCommand::SubmitCode { code });
                                    }
                                    if ui.button("Cancel").clicked() {
                                        let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                                    }
                                });
                            }

                            AuthStage::AwaitingPassword { hint } => {
                                ui.label(
                                    RichText::new("Enter your 2FA Cloud Password:")
                                        .size(13.5)
                                        .color(pal.text_primary),
                                );
                                if !hint.is_empty() {
                                    ui.label(
                                        RichText::new(format!("Hint: {hint}"))
                                            .size(12.0)
                                            .color(pal.accent),
                                    );
                                }
                                ui.add_space(8.0);
                                let resp = ui.add(
                                    TextEdit::singleline(&mut self.password_input)
                                        .password(true)
                                        .desired_width(f32::INFINITY),
                                );
                                let enter =
                                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                ui.add_space(12.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Sign In")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(pal.switch_on),
                                    )
                                    .clicked()
                                    || enter
                                {
                                    let password = std::mem::take(&mut self.password_input);
                                    let _ = self
                                        .cmd_tx
                                        .send(BackendCommand::SubmitPassword { password });
                                }
                            }

                            AuthStage::Disconnected | AuthStage::DemoMode => {
                                if !self.auth_use_phone {
                                    ui.vertical_centered(|ui| {
                                        ui.add_space(8.0);
                                        ui.label(
                                            RichText::new(tr.qr_login_title)
                                                .size(16.0)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                        ui.add_space(12.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Generate QR Code")
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                )
                                                .min_size(Vec2::new(220.0, 36.0))
                                                .fill(pal.switch_on),
                                            )
                                            .clicked()
                                        {
                                            self.start_qr_login();
                                        }
                                        ui.add_space(10.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr.login_by_phone)
                                                        .size(13.5)
                                                        .color(pal.accent),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.auth_use_phone = true;
                                        }
                                    });
                                } else {
                                    // Usual Telegram Phone Login (no forced API ID / API Hash friction!)
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(tr.phone_login_title)
                                                .size(17.0)
                                                .strong()
                                                .color(pal.text_primary),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(tr.phone_login_subtitle)
                                                .size(12.5)
                                                .color(pal.text_secondary),
                                        );
                                    });
                                    ui.add_space(14.0);

                                    Frame::new()
                                        .fill(pal.search_fill)
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(12, 9))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            let resp = ui.add(
                                                TextEdit::singleline(&mut self.config.phone)
                                                    .frame(Frame::NONE)
                                                    .hint_text(
                                                        RichText::new("+7 701 000 0000")
                                                            .color(pal.text_secondary),
                                                    )
                                                    .desired_width(f32::INFINITY),
                                            );
                                            if resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(Key::Enter))
                                            {
                                                let (api_id, api_hash, _) =
                                                    self.config.resolved_api_credentials();
                                                let _ = self.store.save_config(&self.config);
                                                let _ =
                                                    self.cmd_tx.send(BackendCommand::Connect {
                                                        api_id,
                                                        api_hash,
                                                        phone: self.config.phone.clone(),
                                                    });
                                            }
                                        });

                                    ui.add_space(12.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(tr.next_btn)
                                                    .size(14.0)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .min_size(Vec2::new(ui.available_width(), 38.0))
                                            .fill(pal.switch_on),
                                        )
                                        .clicked()
                                    {
                                        let (api_id, api_hash, _) =
                                            self.config.resolved_api_credentials();
                                        self.auth_error = None;
                                        let _ = self.store.save_config(&self.config);
                                        let _ = self.cmd_tx.send(BackendCommand::Connect {
                                            api_id,
                                            api_hash,
                                            phone: self.config.phone.clone(),
                                        });
                                    }

                                    ui.add_space(12.0);
                                    ui.vertical_centered(|ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr.login_by_qr)
                                                        .size(13.5)
                                                        .strong()
                                                        .color(pal.accent),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            self.start_qr_login();
                                        }
                                    });
                                }
                            }
                        }

                        // Subtle collapsible API Settings footer (only needed if user wants custom my.telegram.org keys)
                        if !matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                            ui.add_space(12.0);
                            draw_hairline(ui, ui.available_width(), pal.hairline);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let arrow = if self.show_api_override { "▾" } else { "▸" };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("{arrow} {}", tr.api_settings))
                                                .size(11.5)
                                                .color(pal.text_secondary),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.show_api_override = !self.show_api_override;
                                }
                                let (eff_id, _, is_custom) = self.config.resolved_api_credentials();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(if is_custom {
                                            format!("Custom API #{eff_id}")
                                        } else {
                                            format!("Built-in Open-Source API #{eff_id}")
                                        })
                                        .size(10.8)
                                        .color(pal.text_secondary),
                                    );
                                });
                            });

                            if self.show_api_override {
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            "Paste your own free Telegram API ID & Hash (one-time setup) or bake ONRUSTGRAM_API_ID / ONRUSTGRAM_API_HASH at build time:",
                                        )
                                        .size(11.2)
                                        .color(pal.text_secondary),
                                    )
                                    .wrap(),
                                );
                                ui.hyperlink_to(
                                    RichText::new("Open my.telegram.org/apps ↗")
                                        .size(11.8)
                                        .color(pal.accent),
                                    "https://my.telegram.org/apps",
                                );
                                ui.add_space(6.0);
                                egui::Grid::new("onrustgram_api_override")
                                    .num_columns(2)
                                    .spacing([8.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("API ID:").size(12.0));
                                        ui.add(
                                            TextEdit::singleline(&mut self.config.api_id)
                                                .hint_text("e.g. 24680123")
                                                .desired_width(240.0),
                                        );
                                        ui.end_row();
                                        ui.label(RichText::new("API Hash:").size(12.0));
                                        ui.add(
                                            TextEdit::singleline(&mut self.config.api_hash)
                                                .password(true)
                                                .hint_text("32-char hex string")
                                                .desired_width(240.0),
                                        );
                                        ui.end_row();
                                    });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Save & Generate QR")
                                                    .size(12.0)
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(pal.switch_on),
                                        )
                                        .clicked()
                                    {
                                        self.save_config_secure();
                                        self.start_qr_login();
                                    }
                                });
                            }

                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let proxy_label = if self.show_proxy_in_auth {
                                    "▾ SOCKS5 Proxy"
                                } else {
                                    "▸ SOCKS5 Proxy"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(proxy_label)
                                                .size(11.5)
                                                .color(pal.accent),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    self.show_proxy_in_auth = !self.show_proxy_in_auth;
                                }
                                if self.config.proxy.enabled {
                                    ui.label(
                                        RichText::new(format!(
                                            "({}:{})",
                                            self.config.proxy.host, self.config.proxy.port
                                        ))
                                        .size(11.0)
                                        .color(Color32::from_rgb(90, 210, 128)),
                                    );
                                }
                            });
                            if self.show_proxy_in_auth {
                                ui.add_space(4.0);
                                let mut proxy_dirty = false;
                                if ui
                                    .checkbox(&mut self.config.proxy.enabled, "Use SOCKS5 proxy")
                                    .changed()
                                {
                                    proxy_dirty = true;
                                }
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            TextEdit::singleline(&mut self.config.proxy.host)
                                                .hint_text("127.0.0.1")
                                                .desired_width(150.0),
                                        )
                                        .changed()
                                    {
                                        proxy_dirty = true;
                                    }
                                    ui.label(":");
                                    if ui
                                        .add(
                                            TextEdit::singleline(&mut self.proxy_port_str)
                                                .hint_text("1080")
                                                .desired_width(60.0),
                                        )
                                        .changed()
                                    {
                                        if let Ok(p) = self.proxy_port_str.trim().parse::<u16>() {
                                            self.config.proxy.port = p;
                                            proxy_dirty = true;
                                        }
                                    }
                                    if ui.small_button("Apply").clicked() {
                                        proxy_dirty = true;
                                    }
                                });
                                if proxy_dirty {
                                    let ctx_c = ui.ctx().clone();
                                    self.persist_config(&ctx_c);
                                }
                            }
                        }
                    });
            });
    }

    // ─── Profile QR Code Modal (t.me/<username>) ────────────────────────────────

    fn render_profile_qr_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let (acc_name, acc_user, _, _, _) = self.current_account_display();
        let handle = acc_user.trim_start_matches('@');
        let link = format!("https://t.me/{handle}");

        Area::new(Id::unique("tg_profile_qr_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(24, 18))
                    .show(ui, |ui| {
                        ui.set_width(310.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&acc_name)
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        ui.vertical_centered(|ui| {
                            let (qr_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(220.0), Sense::hover());
                            paint_qr_code(ui.painter(), qr_rect, &link, pal.accent);
                            ui.add_space(10.0);
                            ui.label(RichText::new(&link).size(13.0).color(pal.accent));
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Copy Link").color(Color32::WHITE),
                                        )
                                        .fill(pal.switch_on),
                                    )
                                    .clicked()
                                {
                                    ctx.copy_text(link.clone());
                                    self.toast = Some((format!("Copied {link}"), false));
                                }
                                if ui.button(tr.close).clicked() {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                    });
            });
    }

    // ─── Create Group Modal ─────────────────────────────────────────────────────

    fn render_create_group_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);

        Area::new(Id::unique("tg_create_group_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(22, 18))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr.new_group)
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Group name:")
                                .size(12.5)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        Frame::new()
                            .fill(pal.search_fill)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    TextEdit::singleline(&mut self.new_group_title)
                                        .frame(Frame::NONE)
                                        .hint_text("e.g. Rust Study Group")
                                        .desired_width(f32::INFINITY),
                                );
                            });

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Add members (optional):")
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        let contacts = self.contacts.clone();
                        ScrollArea::vertical()
                            .id_salt("tg_new_group_members")
                            .max_height(180.0)
                            .show(ui, |ui| {
                                for c in contacts {
                                    let mut checked = self.new_group_members.contains(&c.peer_id);
                                    if ui.checkbox(&mut checked, &c.name).changed() {
                                        if checked {
                                            self.new_group_members.insert(c.peer_id);
                                        } else {
                                            self.new_group_members.remove(&c.peer_id);
                                        }
                                    }
                                }
                            });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let can_create = !self.new_group_title.trim().is_empty();
                            if ui
                                .add_enabled(
                                    can_create,
                                    egui::Button::new(
                                        RichText::new(tr.create_btn)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(pal.switch_on),
                                )
                                .clicked()
                            {
                                let title = self.new_group_title.trim().to_string();
                                let members: Vec<(i64, i64)> = self
                                    .contacts
                                    .iter()
                                    .filter(|c| self.new_group_members.contains(&c.peer_id))
                                    .map(|c| (c.peer_id, c.access_hash))
                                    .collect();
                                if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                    let _ = self
                                        .cmd_tx
                                        .send(BackendCommand::CreateGroup { title, members });
                                } else {
                                    let new_id = -(950_000 + (now_unix() % 40_000));
                                    let summary = ChatSummary {
                                        peer_id: new_id,
                                        kind: ChatKind::Group,
                                        title: title.clone(),
                                        member_count: Some((members.len() + 1) as i32),
                                        last_message_preview: "Group created".into(),
                                        last_timestamp: now_unix(),
                                        ..Default::default()
                                    };
                                    let _ = self.store.upsert_chat(summary.clone());
                                    self.refresh_local_state();
                                    self.select_chat(summary);
                                    self.toast =
                                        Some((format!("Created group '{title}'."), false));
                                }
                                self.active_modal = ActiveModal::None;
                            }
                            if ui.button(tr.cancel_btn).clicked() {
                                self.active_modal = ActiveModal::None;
                            }
                        });
                        });
                    });
            });
    }

    // ─── Create Channel Modal ───────────────────────────────────────────────────

    fn render_create_channel_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);

        Area::new(Id::unique("tg_create_channel_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(22, 18))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr.new_channel)
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Channel name:")
                                .size(12.5)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        Frame::new()
                            .fill(pal.search_fill)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    TextEdit::singleline(&mut self.new_channel_title)
                                        .frame(Frame::NONE)
                                        .hint_text("e.g. OnRustGram Updates")
                                        .desired_width(f32::INFINITY),
                                );
                            });

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Description (optional):")
                                .size(12.5)
                                .color(pal.text_secondary),
                        );
                        ui.add_space(4.0);
                        Frame::new()
                            .fill(pal.search_fill)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    TextEdit::multiline(&mut self.new_channel_about)
                                        .frame(Frame::NONE)
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY),
                                );
                            });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let can_create = !self.new_channel_title.trim().is_empty();
                            if ui
                                .add_enabled(
                                    can_create,
                                    egui::Button::new(
                                        RichText::new(tr.create_btn)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(pal.switch_on),
                                )
                                .clicked()
                            {
                                let title = self.new_channel_title.trim().to_string();
                                let about = self.new_channel_about.trim().to_string();
                                if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                    let _ = self
                                        .cmd_tx
                                        .send(BackendCommand::CreateChannel { title, about });
                                } else {
                                    let new_id = -(1_000_000_950_000 + (now_unix() % 40_000));
                                    let summary = ChatSummary {
                                        peer_id: new_id,
                                        kind: ChatKind::Channel,
                                        title: title.clone(),
                                        member_count: Some(1),
                                        pinned_message: if about.is_empty() {
                                            None
                                        } else {
                                            Some(about)
                                        },
                                        last_message_preview: "Channel created".into(),
                                        last_timestamp: now_unix(),
                                        ..Default::default()
                                    };
                                    let _ = self.store.upsert_chat(summary.clone());
                                    self.refresh_local_state();
                                    self.select_chat(summary);
                                    self.toast =
                                        Some((format!("Created channel '{title}'."), false));
                                }
                                self.active_modal = ActiveModal::None;
                            }
                            if ui.button(tr.cancel_btn).clicked() {
                                self.active_modal = ActiveModal::None;
                            }
                        });
                        });
                    });
            });
    }

    // ─── Add Contact Modal ──────────────────────────────────────────────────────

    fn render_add_contact_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);

        Area::new(Id::unique("tg_add_contact_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(22, 18))
                    .show(ui, |ui| {
                        ui.set_width(350.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr.add_contact)
                                    .size(16.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        egui::Grid::new("tg_add_contact_grid")
                            .num_columns(2)
                            .spacing([8.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("First Name:");
                                ui.add(
                                    TextEdit::singleline(&mut self.new_contact_first)
                                        .desired_width(220.0),
                                );
                                ui.end_row();
                                ui.label("Last Name:");
                                ui.add(
                                    TextEdit::singleline(&mut self.new_contact_last)
                                        .desired_width(220.0),
                                );
                                ui.end_row();
                                ui.label("Phone:");
                                ui.add(
                                    TextEdit::singleline(&mut self.new_contact_phone)
                                        .hint_text("+7 701 ...")
                                        .desired_width(220.0),
                                );
                                ui.end_row();
                            });

                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let ok = !self.new_contact_first.trim().is_empty()
                                && !self.new_contact_phone.trim().is_empty();
                            if ui
                                .add_enabled(
                                    ok,
                                    egui::Button::new(
                                        RichText::new(tr.create_btn)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(pal.switch_on),
                                )
                                .clicked()
                            {
                                let first = self.new_contact_first.trim().to_string();
                                let last = self.new_contact_last.trim().to_string();
                                let phone = self.new_contact_phone.trim().to_string();
                                if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                    let _ = self.cmd_tx.send(BackendCommand::AddContact {
                                        first_name: first,
                                        last_name: last,
                                        phone,
                                    });
                                } else {
                                    let full = if last.is_empty() {
                                        first.clone()
                                    } else {
                                        format!("{first} {last}")
                                    };
                                    let entry = ContactEntry {
                                        peer_id: 950_000 + (now_unix() % 40_000),
                                        access_hash: 0,
                                        name: full.clone(),
                                        username: None,
                                        status_text: "last seen just now".into(),
                                        is_online: false,
                                        mutual: true,
                                    };
                                    self.contacts.push(entry);
                                    self.toast = Some((format!("Added contact '{full}'."), false));
                                }
                                self.active_modal = ActiveModal::Contacts;
                            }
                            if ui.button(tr.cancel_btn).clicked() {
                                self.active_modal = ActiveModal::Contacts;
                            }
                        });
                        });
                    });
            });
    }

    fn render_forward_picker_modal(&mut self, ctx: &egui::Context) {
        let pal = self.palette();
        let tr = strings(self.config.language);
        let modal_w = 390.0;
        let msg_count = self.forward_msg_ids.len();
        let mut target_chat: Option<ChatSummary> = None;

        Area::new(Id::unique("tg_forward_picker_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({msg_count} msg{})",
                                    tr.forward_message,
                                    if msg_count == 1 { "" } else { "s" }
                                ))
                                .size(16.0)
                                .strong()
                                .color(pal.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .clicked()
                                {
                                    self.active_modal = ActiveModal::None;
                                }
                            });
                        });
                        ui.add_space(8.0);

                        let drop_color = if self.forward_drop_author {
                            pal.accent
                        } else {
                            pal.text_primary
                        };
                        ui.checkbox(
                            &mut self.forward_drop_author,
                            RichText::new("Hide sender name (No-Quote / Anonymous Forward)")
                                .size(12.2)
                                .color(drop_color),
                        );
                        ui.add_space(8.0);

                        Frame::new()
                            .fill(pal.search_fill)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    TextEdit::singleline(&mut self.forward_search)
                                        .frame(Frame::NONE)
                                        .hint_text("Search target chat...")
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        ui.add_space(8.0);

                        let q = self.forward_search.trim().to_lowercase();
                        let chats = self.chats.clone();
                        ScrollArea::vertical()
                            .id_salt("tg_forward_target_list")
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for chat in chats {
                                    if !q.is_empty() && !chat.title.to_lowercase().contains(&q) {
                                        continue;
                                    }
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(modal_w - 40.0, 46.0),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(8),
                                            pal.hover_row,
                                        );
                                    }
                                    let av = pos2(rect.left() + 22.0, rect.center().y);
                                    ui.painter().circle_filled(
                                        av,
                                        16.0,
                                        avatar_color_for(chat.peer_id),
                                    );
                                    ui.painter().text(
                                        av,
                                        Align2::CENTER_CENTER,
                                        initials_for(&chat.title),
                                        FontId::proportional(11.5),
                                        Color32::WHITE,
                                    );
                                    ui.painter().text(
                                        pos2(rect.left() + 48.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        truncate_str(&chat.title, 34),
                                        FontId::proportional(13.0),
                                        pal.text_primary,
                                    );
                                    if resp.clicked() {
                                        target_chat = Some(chat);
                                    }
                                }
                            });
                    });
            });

        if let Some(dest) = target_chat {
            self.execute_forward(dest);
        }
    }

    // ─── In-App Fullscreen Image Lightbox Viewer ────────────────────────────────

    fn render_lightbox_overlay(&mut self, ctx: &egui::Context) {
        let Some((path_str, caption)) = self.lightbox_image.clone() else {
            return;
        };
        let pal = self.palette();
        let screen = ctx.content_rect();

        // Collect all local photos in current chat for ← / → gallery navigation
        let gallery: Vec<(String, String)> = self
            .selected_chat_id
            .and_then(|cid| self.messages_by_chat.get(&cid))
            .map(|msgs| {
                msgs.iter()
                    .filter(|m| m.attachment_is_image)
                    .filter_map(|m| {
                        m.attachment_path
                            .as_ref()
                            .map(|p| (p.clone(), m.text.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let cur_idx = gallery.iter().position(|(p, _)| p == &path_str);

        let (esc, left, right, scroll_y) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.smooth_scroll_delta.y,
            )
        });
        if esc {
            self.lightbox_image = None;
            return;
        }
        if scroll_y.abs() > 1.0 {
            let factor = if scroll_y > 0.0 { 1.12 } else { 0.89 };
            self.lightbox_zoom = (self.lightbox_zoom * factor).clamp(0.4, 4.0);
        }
        if left {
            if let Some(i) = cur_idx.filter(|&i| i > 0) {
                self.lightbox_image = Some(gallery[i - 1].clone());
                self.lightbox_zoom = 1.0;
                return;
            }
        }
        if right {
            if let Some(i) = cur_idx.filter(|&i| i + 1 < gallery.len()) {
                self.lightbox_image = Some(gallery[i + 1].clone());
                self.lightbox_zoom = 1.0;
                return;
            }
        }

        let tex = self.get_or_load_lightbox_texture(ctx, &path_str);

        Area::new(Id::unique("tg_lightbox_overlay"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (bg_rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    bg_rect,
                    CornerRadius::ZERO,
                    Color32::from_black_alpha(225),
                );
            });

        Area::new(Id::unique("tg_lightbox_content"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        let max_img_w = (screen.width() - 120.0).clamp(320.0, 1080.0);
                        let max_img_h = (screen.height() - 180.0).clamp(240.0, 640.0);

                        // Top toolbar: gallery index, zoom controls, Copy Image, Save As, External, Close
                        ui.horizontal(|ui| {
                            if let Some(i) = cur_idx {
                                if i > 0 && ui.small_button("◀ Prev").clicked() {
                                    self.lightbox_image = Some(gallery[i - 1].clone());
                                    self.lightbox_zoom = 1.0;
                                }
                                ui.label(
                                    RichText::new(format!("{} / {}", i + 1, gallery.len()))
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                );
                                if i + 1 < gallery.len() && ui.small_button("Next ▶").clicked() {
                                    self.lightbox_image = Some(gallery[i + 1].clone());
                                    self.lightbox_zoom = 1.0;
                                }
                            }
                            ui.separator();
                            if ui.small_button("−").clicked() {
                                self.lightbox_zoom = (self.lightbox_zoom * 0.85).clamp(0.4, 4.0);
                            }
                            if ui
                                .small_button(format!("{}%", (self.lightbox_zoom * 100.0) as u32))
                                .clicked()
                            {
                                self.lightbox_zoom = 1.0;
                            }
                            if ui.small_button("+").clicked() {
                                self.lightbox_zoom = (self.lightbox_zoom * 1.18).clamp(0.4, 4.0);
                            }
                            ui.separator();
                            if ui.small_button("Copy Image").clicked() {
                                if let Ok(img) = image::open(&path_str) {
                                    let rgba = img.to_rgba8();
                                    let data = arboard::ImageData {
                                        width: rgba.width() as usize,
                                        height: rgba.height() as usize,
                                        bytes: std::borrow::Cow::Owned(rgba.into_raw()),
                                    };
                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                        if cb.set_image(data).is_ok() {
                                            self.toast =
                                                Some(("Copied image to clipboard.".into(), false));
                                        }
                                    }
                                }
                            }
                            if ui.small_button("Save As...").clicked() {
                                let default_name = std::path::Path::new(&path_str)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("photo.png");
                                if let Some(dest) = rfd::FileDialog::new()
                                    .set_file_name(default_name)
                                    .save_file()
                                {
                                    if std::fs::copy(&path_str, &dest).is_ok() {
                                        self.toast = Some((
                                            format!("Saved image to {}", dest.display()),
                                            false,
                                        ));
                                    }
                                }
                            }
                            if ui.small_button("Open External").clicked() {
                                self.open_file_safe(std::path::Path::new(&path_str));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    Color32::WHITE,
                                )
                                .clicked()
                                {
                                    self.lightbox_image = None;
                                }
                            });
                        });

                        ui.add_space(8.0);
                        ScrollArea::both()
                            .id_salt("tg_lightbox_scroll")
                            .max_width(max_img_w)
                            .max_height(max_img_h)
                            .show(ui, |ui| {
                                if let Some(t) = &tex {
                                    let orig = t.resolution_vec2();
                                    let fit = (max_img_w / orig.x.max(1.0))
                                        .min(max_img_h / orig.y.max(1.0))
                                        .min(1.0);
                                    let disp = orig * fit * self.lightbox_zoom;
                                    ui.add(
                                        egui::Image::from_texture(t)
                                            .fit_to_exact_size(disp)
                                            .corner_radius(CornerRadius::same(6)),
                                    );
                                } else {
                                    ui.label("Could not decode image file.");
                                }
                            });

                        if !caption.is_empty() {
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&caption).size(13.0).color(pal.text_primary),
                                )
                                .wrap(),
                            );
                        }
                    });
            });
    }

    // ─── In-App Text / Code File Full Viewer Modal ──────────────────────────────

    fn render_text_viewer_modal(&mut self, ctx: &egui::Context) {
        let Some((fname, fpath, content)) = self.text_viewer.clone() else {
            return;
        };
        let pal = self.palette();
        let screen = ctx.content_rect();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.text_viewer = None;
            return;
        }

        Area::new(Id::unique("tg_text_viewer_scrim"))
            .order(Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(165));
                if resp.clicked() {
                    self.text_viewer = None;
                }
            });

        Area::new(Id::unique("tg_text_viewer_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let modal_w = (screen.width() - 160.0).clamp(420.0, 780.0);
                let modal_h = (screen.height() - 140.0).clamp(320.0, 560.0);
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&fname)
                                    .size(15.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            ui.separator();
                            if ui.small_button("Copy All").clicked() {
                                ctx.copy_text(content.clone());
                                self.toast =
                                    Some((format!("Copied contents of {fname}."), false));
                            }
                            if ui.small_button("Save As...").clicked() {
                                if let Some(dest) =
                                    rfd::FileDialog::new().set_file_name(&fname).save_file()
                                {
                                    if std::fs::copy(&fpath, &dest).is_ok() {
                                        self.toast = Some((
                                            format!("Saved to {}", dest.display()),
                                            false,
                                        ));
                                    }
                                }
                            }
                            if ui.small_button("Open External").clicked() {
                                self.open_file_safe(std::path::Path::new(&fpath));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::Close,
                                    22.0,
                                    pal.icon_muted,
                                    Color32::WHITE,
                                )
                                .clicked()
                                {
                                    self.text_viewer = None;
                                }
                            });
                        });
                        ui.add_space(8.0);
                        Frame::new()
                            .fill(pal.chat_canvas)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ScrollArea::both()
                                    .id_salt("tg_text_viewer_scroll")
                                    .max_height(modal_h - 60.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        for (idx, line) in content.lines().enumerate() {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!("{:>4} ", idx + 1))
                                                        .font(FontId::monospace(11.5))
                                                        .color(pal.text_secondary),
                                                );
                                                ui.label(
                                                    RichText::new(line)
                                                        .font(FontId::monospace(12.0))
                                                        .color(pal.text_primary),
                                                );
                                            });
                                        }
                                    });
                            });
                    });
            });
    }

    // ─── Custom Frameless AyuGram / Telegram Desktop Titlebar (Screenshot 5!) ──

    fn render_custom_titlebar(&mut self, ui: &mut Ui) {
        let pal = self.palette();
        let bar_bg = if self.config.night_mode {
            Color32::from_rgb(31, 41, 54) // #1F2936 exact AyuGramDesktop top strip
        } else {
            Color32::from_rgb(238, 242, 246)
        };
        let is_max = ui
            .ctx()
            .input(|i| i.viewport().maximized.unwrap_or(false));

        egui::Panel::top("tg_custom_titlebar")
            .exact_size(28.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(bar_bg)
                    .inner_margin(Margin::ZERO)
                    .stroke(Stroke::new(1.0, pal.hairline)),
            )
            .show(ui, |ui| {
                let bar_rect = ui.max_rect();

                #[cfg(target_os = "macos")]
                {
                    let controls_w = 72.0;
                    let drag_rect = Rect::from_min_max(
                        pos2((bar_rect.left() + controls_w).min(bar_rect.right()), bar_rect.top()),
                        bar_rect.max,
                    );
                    let drag_resp = ui.interact(
                        drag_rect,
                        Id::unique("tg_titlebar_drag"),
                        Sense::click_and_drag(),
                    );
                    if drag_resp.double_clicked() {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                    } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }

                    // Native macOS traffic-light buttons on the left (Close, Minimize, Zoom)
                    let cy = bar_rect.center().y;
                    let dots = [
                        (bar_rect.left() + 18.0, Color32::from_rgb(255, 95, 86), "tg_mac_close", 0),
                        (bar_rect.left() + 38.0, Color32::from_rgb(255, 189, 46), "tg_mac_min", 1),
                        (bar_rect.left() + 58.0, Color32::from_rgb(39, 201, 63), "tg_mac_max", 2),
                    ];
                    for (cx, col, id_str, kind) in dots {
                        let r = Rect::from_center_size(pos2(cx, cy), Vec2::splat(14.0));
                        let resp = ui.interact(r, Id::unique(id_str), Sense::click());
                        ui.painter().circle_filled(
                            pos2(cx, cy),
                            if resp.hovered() { 6.5 } else { 5.8 },
                            col,
                        );
                        if resp.clicked() {
                            match kind {
                                0 => self.handle_close_action(ui.ctx()),
                                1 => ui
                                    .ctx()
                                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                                _ => ui
                                    .ctx()
                                    .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max)),
                            }
                        }
                    }

                    let mut left_x = bar_rect.left() + controls_w + 8.0;
                    if self.config.streamer_mode {
                        let g = ui.painter().layout_no_wrap(
                            "STREAMER MODE".to_string(),
                            FontId::proportional(10.0),
                            Color32::from_rgb(245, 185, 66),
                        );
                        let w = g.size().x;
                        ui.painter().galley(
                            pos2(left_x, cy - g.size().y * 0.5),
                            g,
                            Color32::WHITE,
                        );
                        left_x += w + 12.0;
                    }
                    if self.config.proxy.enabled {
                        ui.painter().text(
                            pos2(left_x, cy),
                            Align2::LEFT_CENTER,
                            "SOCKS5",
                            FontId::proportional(10.0),
                            pal.accent,
                        );
                    }
                }

                #[cfg(not(target_os = "macos"))]
                {
                let btn_w = 42.0;
                let controls_w = btn_w * 3.0;
                let drag_rect = Rect::from_min_max(
                    bar_rect.min,
                    pos2((bar_rect.right() - controls_w).max(bar_rect.left()), bar_rect.bottom()),
                );

                // Drag anywhere on the titlebar to move the window; double-click to maximize/restore
                let drag_resp = ui.interact(
                    drag_rect,
                    Id::unique("tg_titlebar_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                // Subtle optional indicator when Streamer Mode or SOCKS5 Proxy is active
                let mut left_x = bar_rect.left() + 12.0;
                if self.config.streamer_mode {
                    let g = ui.painter().layout_no_wrap(
                        "STREAMER MODE".to_string(),
                        FontId::proportional(10.0),
                        Color32::from_rgb(245, 185, 66),
                    );
                    let w = g.size().x;
                    ui.painter().galley(
                        pos2(left_x, bar_rect.center().y - g.size().y * 0.5),
                        g,
                        Color32::WHITE,
                    );
                    left_x += w + 12.0;
                }
                if self.config.proxy.enabled {
                    ui.painter().text(
                        pos2(left_x, bar_rect.center().y),
                        Align2::LEFT_CENTER,
                        "SOCKS5",
                        FontId::proportional(10.0),
                        pal.accent,
                    );
                }

                // Right-side crisp Telegram / Windows / Linux chrome buttons: —  □  ×
                let min_rect = Rect::from_min_size(
                    pos2(bar_rect.right() - btn_w * 3.0, bar_rect.top()),
                    Vec2::new(btn_w, bar_rect.height()),
                );
                let max_rect = Rect::from_min_size(
                    pos2(bar_rect.right() - btn_w * 2.0, bar_rect.top()),
                    Vec2::new(btn_w, bar_rect.height()),
                );
                let close_rect = Rect::from_min_size(
                    pos2(bar_rect.right() - btn_w, bar_rect.top()),
                    Vec2::new(btn_w, bar_rect.height()),
                );

                let hover_neutral = if self.config.night_mode {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18)
                } else {
                    Color32::from_rgba_unmultiplied(0, 0, 0, 14)
                };

                let min_resp =
                    ui.interact(min_rect, Id::unique("tg_win_min"), Sense::click());
                if min_resp.hovered() {
                    ui.painter()
                        .rect_filled(min_rect, CornerRadius::ZERO, hover_neutral);
                }
                paint_icon(
                    ui.painter(),
                    min_rect.shrink(6.0),
                    Icon::WindowMin,
                    if min_resp.hovered() {
                        pal.text_primary
                    } else {
                        pal.icon_muted
                    },
                );
                if min_resp.clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }

                let max_resp =
                    ui.interact(max_rect, Id::unique("tg_win_max"), Sense::click());
                if max_resp.hovered() {
                    ui.painter()
                        .rect_filled(max_rect, CornerRadius::ZERO, hover_neutral);
                }
                paint_icon(
                    ui.painter(),
                    max_rect.shrink(6.0),
                    if is_max {
                        Icon::WindowRestore
                    } else {
                        Icon::WindowMax
                    },
                    if max_resp.hovered() {
                        pal.text_primary
                    } else {
                        pal.icon_muted
                    },
                );
                if max_resp.clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
                }

                let close_resp =
                    ui.interact(close_rect, Id::unique("tg_win_close"), Sense::click());
                if close_resp.hovered() {
                    ui.painter().rect_filled(
                        close_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(217, 65, 78),
                    );
                }
                paint_icon(
                    ui.painter(),
                    close_rect.shrink(6.0),
                    Icon::WindowClose,
                    if close_resp.hovered() {
                        Color32::WHITE
                    } else {
                        pal.icon_muted
                    },
                );
                if close_resp.clicked() {
                    self.handle_close_action(ui.ctx());
                }
                }
            });
    }

    fn handle_close_action(&mut self, ctx: &egui::Context) {
        if self.config.minimize_to_tray && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            if !self.tray_hint_shown && self.config.notifications_enabled {
                self.tray_hint_shown = true;
                let tray_body = if cfg!(target_os = "macos") {
                    "Running in the macOS menu bar. Click the icon to reopen."
                } else {
                    "Running in the system tray. Click the tray icon to reopen."
                };
                send_desktop_notification("OnRustGram".into(), tray_body.into());
            }
        } else {
            self.quit_cleanly();
        }
    }

    fn quit_cleanly(&self) {
        self.save_config_secure();
        if let Some(key) = self.active_crypto_key.as_ref() {
            for acc in &self.config.accounts {
                let p = self.data_dir.join(&acc.session_file);
                let _ = encrypt_file_in_place(&p, key);
            }
        }
        std::process::exit(0);
    }

    fn step_chat_selection(&mut self, delta: isize) {
        let list: Vec<ChatSummary> = self
            .chats
            .iter()
            .filter(|c| c.is_archived() == self.viewing_archive)
            .cloned()
            .collect();
        if list.is_empty() {
            return;
        }
        let next_idx = match self
            .selected_chat_id
            .and_then(|sel| list.iter().position(|c| c.peer_id == sel))
        {
            Some(i) => (i as isize + delta).clamp(0, list.len() as isize - 1) as usize,
            None => 0,
        };
        self.select_chat(list[next_idx].clone());
    }

    fn handle_borderless_resize(&self, ctx: &egui::Context) {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if is_max {
            return;
        }
        let rect = ctx.content_rect();
        let border = 5.0;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let pressed = ctx.input(|i| i.pointer.primary_pressed());
        let Some(p) = pointer else {
            return;
        };

        let left = p.x <= rect.left() + border;
        let right = p.x >= rect.right() - border;
        let top = p.y <= rect.top() + border;
        let bottom = p.y >= rect.bottom() - border;

        let dir = match (left, right, top, bottom) {
            (true, _, true, _) => Some((
                egui::ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNorthWest,
            )),
            (_, true, true, _) => Some((
                egui::ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNorthEast,
            )),
            (true, _, _, true) => Some((
                egui::ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeSouthWest,
            )),
            (_, true, _, true) => Some((
                egui::ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeSouthEast,
            )),
            (true, _, _, _) => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
            (_, true, _, _) => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
            (_, _, true, _) => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
            (_, _, _, true) => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
            _ => None,
        };
        if let Some((resize_dir, cursor)) = dir {
            ctx.set_cursor_icon(cursor);
            if pressed {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
            }
        }
    }

    fn render_floating_toast(&mut self, ctx: &egui::Context) {
        let Some((msg, is_err)) = self.toast.clone() else {
            return;
        };
        let now_f = now_unix() as f64;
        if self.toast_expires_at > 0.0 && now_f >= self.toast_expires_at {
            self.toast = None;
            return;
        }
        if self.toast_expires_at > now_f {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }

        let pal = self.palette();
        let bg = if is_err {
            Color32::from_rgba_unmultiplied(156, 36, 52, 240)
        } else {
            Color32::from_rgba_unmultiplied(30, 44, 58, 240)
        };

        Area::new(Id::unique("tg_floating_toast"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -64.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(bg)
                    .stroke(Stroke::new(1.0, pal.search_fill))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(msg).size(12.2).color(Color32::WHITE));
                            ui.add_space(6.0);
                            if icon_button(
                                ui,
                                Icon::Close,
                                18.0,
                                Color32::from_rgb(200, 215, 230),
                                Color32::WHITE,
                            )
                            .clicked()
                            {
                                self.toast = None;
                            }
                        });
                    });
            });
    }
}

impl eframe::App for OnRustGramApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        if !self.tray_initialized {
            self.tray_initialized = true;
            self.tray = TrayController::try_new(ui.ctx().clone());
        }
        self.drain_backend_events();

        // Poll Windows System Tray menu & click actions
        if let Some(tray) = self.tray.as_ref() {
            let actions = tray.poll_actions();
            let ctx = ui.ctx().clone();
            for act in actions {
                match act {
                    TrayAction::ShowWindow => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    TrayAction::ToggleGhost => {
                        self.config.ghost.ghost_mode = !self.config.ghost.ghost_mode;
                        self.persist_config(&ctx);
                    }
                    TrayAction::LockApp => {
                        self.lock_app_now();
                    }
                    TrayAction::Quit => {
                        self.quit_cleanly();
                    }
                }
            }
        }

        // Intercept OS Alt+F4 / taskbar close cleanly (minimize to tray when enabled!)
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            if self.config.minimize_to_tray && self.tray.is_some() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.handle_close_action(ui.ctx());
                return;
            } else if let Some(key) = self.active_crypto_key.as_ref() {
                for acc in &self.config.accounts {
                    let p = self.data_dir.join(&acc.session_file);
                    let _ = encrypt_file_in_place(&p, key);
                }
            }
        }

        // Borderless resize edges + sleek AyuGram custom top bar!
        let ctx_top = ui.ctx().clone();
        self.handle_borderless_resize(&ctx_top);
        self.render_custom_titlebar(ui);

        // Auto-lock inactivity check when passcode & auto_lock_minutes are enabled
        if !self.app_locked && self.config.has_passcode() && self.config.auto_lock_minutes > 0 {
            let now_f = now_unix() as f64;
            let had_input = ui.ctx().input(|i| {
                i.pointer.any_pressed()
                    || i.pointer.delta().length_sq() > 0.5
                    || !i.events.is_empty()
            });
            if had_input {
                self.last_activity_unix = now_f;
            } else if now_f - self.last_activity_unix
                >= (self.config.auto_lock_minutes as f64) * 60.0
            {
                self.lock_app_now();
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(5));
            }
        }

        // Local Passcode Lock Screen — blocks entire UI until unlocked
        if self.app_locked {
            let pal = self.palette();
            egui::CentralPanel::default()
                .frame(Frame::new().fill(pal.chat_canvas))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        Frame::new()
                            .fill(pal.sidebar_bg)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::same(28))
                            .show(ui, |ui| {
                                ui.set_max_width(340.0);
                                ui.vertical_centered(|ui| {
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        ic_r.center(),
                                        24.0,
                                        pal.switch_on,
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        ic_r.shrink(12.0),
                                        Icon::Lock,
                                        Color32::WHITE,
                                    );
                                    ui.add_space(12.0);
                                    ui.label(
                                        RichText::new("OnRustGram is Locked")
                                            .size(18.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(
                                            "Enter your local passcode to decrypt sessions and continue.",
                                        )
                                        .size(12.2)
                                        .color(pal.text_secondary),
                                    );
                                    ui.add_space(14.0);
                                    let resp = ui.add(
                                        TextEdit::singleline(&mut self.unlock_input)
                                            .password(true)
                                            .hint_text("Enter passcode...")
                                            .desired_width(240.0),
                                    );
                                    let enter = resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter));
                                    ui.add_space(10.0);
                                    if let Some(err) = &self.unlock_error {
                                        ui.label(
                                            RichText::new(err)
                                                .size(12.0)
                                                .color(Color32::from_rgb(239, 91, 91)),
                                        );
                                        ui.add_space(6.0);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Unlock")
                                                    .size(13.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(pal.switch_on)
                                            .min_size(Vec2::new(140.0, 34.0)),
                                        )
                                        .clicked()
                                        || enter
                                    {
                                        self.attempt_unlock();
                                    }
                                });
                            });
                    });
                });
            return;
        }

        // Global Telegram Desktop keyboard shortcuts
        let (ctrl_k, ctrl_v, ctrl_shift_s, ctrl_l, ctrl_w, ctrl_q, alt_up, alt_down, tab_key, esc) =
            ui.ctx().input(|i| {
                let ck = i.modifiers.command && (i.key_pressed(Key::K) || i.key_pressed(Key::F));
                let cv = i.modifiers.command && i.key_pressed(Key::V);
                let css = i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::S);
                let cl = i.modifiers.command && i.key_pressed(Key::L);
                let cw = i.modifiers.command && i.key_pressed(Key::W);
                let cq = i.modifiers.command && i.key_pressed(Key::Q);
                let au = i.modifiers.alt && i.key_pressed(Key::ArrowUp);
                let ad = i.modifiers.alt && i.key_pressed(Key::ArrowDown);
                let tk = if i.modifiers.command {
                    if i.key_pressed(Key::Num1) {
                        Some(ChatFolderTab::All)
                    } else if i.key_pressed(Key::Num2) {
                        Some(ChatFolderTab::Unread)
                    } else if i.key_pressed(Key::Num3) {
                        Some(ChatFolderTab::Direct)
                    } else if i.key_pressed(Key::Num4) {
                        Some(ChatFolderTab::Groups)
                    } else if i.key_pressed(Key::Num5) {
                        Some(ChatFolderTab::Channels)
                    } else {
                        None
                    }
                } else {
                    None
                };
                (ck, cv, css, cl, cw, cq, au, ad, tk, i.key_pressed(Key::Escape))
            });
        if ctrl_q {
            self.quit_cleanly();
        }
        if ctrl_w {
            self.handle_close_action(ui.ctx());
        }
        if let Some(tab) = tab_key {
            self.active_folder_tab = tab;
            self.viewing_archive = false;
        }
        if alt_up && self.active_modal == ActiveModal::None {
            self.step_chat_selection(-1);
        }
        if alt_down && self.active_modal == ActiveModal::None {
            self.step_chat_selection(1);
        }
        if ctrl_shift_s {
            self.config.streamer_mode = !self.config.streamer_mode;
            let ctx_c = ui.ctx().clone();
            self.persist_config(&ctx_c);
            self.toast = Some((
                if self.config.streamer_mode {
                    "Streamer Mode ON (avatars, handles & previews masked).".into()
                } else {
                    "Streamer Mode OFF.".into()
                },
                false,
            ));
        }
        if ctrl_l {
            self.lock_app_now();
        }
        if ctrl_k {
            self.viewing_archive = false;
            self.focus_chat_search = true;
        }
        if ctrl_v
            && self.selected_chat_id.is_some()
            && self.active_modal == ActiveModal::None
            && self.lightbox_image.is_none()
            && self.text_viewer.is_none()
        {
            let _ = self.paste_clipboard_image();
        }
        if esc
            && self.active_modal == ActiveModal::None
            && self.lightbox_image.is_none()
            && self.text_viewer.is_none()
            && !self.drawer_open
        {
            if self.emoji_picker_open {
                self.emoji_picker_open = false;
            } else if self.editing_msg.is_some() {
                self.editing_msg = None;
                self.composer_text.clear();
            } else if self.reply_to_msg.is_some() {
                self.reply_to_msg = None;
            } else if self.viewing_archive {
                self.viewing_archive = false;
            }
        }

        self.render_sidebar(ui);
        self.render_main_pane(ui);
        let ctx = ui.ctx().clone();
        let modal_was_open = self.active_modal != ActiveModal::None;
        self.render_drawer(&ctx);
        self.render_active_modal(&ctx, modal_was_open);
        self.render_lightbox_overlay(&ctx);
        self.render_text_viewer_modal(&ctx);
        self.render_floating_toast(&ctx);
    }
}

/// Returns true if a file extension represents an executable, script, shortcut, or installer
/// that must NEVER be auto-executed directly from a chat click.
pub fn is_dangerous_executable_path(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "bat"
            | "cmd"
            | "com"
            | "scr"
            | "pif"
            | "msi"
            | "msp"
            | "mst"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "ps1"
            | "psm1"
            | "psd1"
            | "hta"
            | "lnk"
            | "url"
            | "reg"
            | "dll"
            | "cpl"
            | "jar"
            | "jnlp"
            | "sh"
            | "bash"
            | "zsh"
            | "csh"
            | "command"
            | "app"
            | "dmg"
            | "pkg"
            | "deb"
            | "rpm"
            | "appimage"
            | "desktop"
            | "run"
            | "elf"
            | "bin"
    )
}

/// Safely reveals a file in the OS file manager without executing it.
fn reveal_path_in_os(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

fn open_path_in_os(path: &std::path::Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(test)]
mod ui_security_tests {
    use super::*;

    #[test]
    fn dangerous_executable_guard_flags_scripts_and_allows_media() {
        assert!(is_dangerous_executable_path(std::path::Path::new("invoice.pdf.exe")));
        assert!(is_dangerous_executable_path(std::path::Path::new("payload.ps1")));
        assert!(is_dangerous_executable_path(std::path::Path::new("run.sh")));
        assert!(is_dangerous_executable_path(std::path::Path::new("Fake.LNK")));
        assert!(is_dangerous_executable_path(std::path::Path::new("installer.dmg")));
        assert!(!is_dangerous_executable_path(std::path::Path::new("photo.jpg")));
        assert!(!is_dangerous_executable_path(std::path::Path::new("notes.txt")));
        assert!(!is_dangerous_executable_path(std::path::Path::new("document.pdf")));
    }
}

// ─── Reusable Telegram Desktop UI primitives ────────────────────────────────────

fn drawer_menu_item(
    ui: &mut Ui,
    width: f32,
    icon: Icon,
    label: &str,
    pal: TgPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.hover_row);
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 32.0, rect.center().y), Vec2::splat(19.0)),
        icon,
        pal.icon_muted,
    );
    ui.painter().text(
        pos2(rect.left() + 62.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        pal.text_primary,
    );
    resp
}

fn drawer_toggle_item(
    ui: &mut Ui,
    width: f32,
    icon: Icon,
    label: &str,
    value: &mut bool,
    pal: TgPalette,
) -> bool {
    let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    if row_resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.hover_row);
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 32.0, rect.center().y), Vec2::splat(19.0)),
        icon,
        pal.icon_muted,
    );
    ui.painter().text(
        pos2(rect.left() + 62.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        pal.text_primary,
    );

    let sw_rect = Rect::from_min_size(
        pos2(rect.right() - 54.0, rect.center().y - 9.5),
        Vec2::new(36.0, 19.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sw_rect));
    let sw_resp = telegram_switch(&mut child, value, pal.switch_on, pal.switch_off);
    if sw_resp.changed() {
        true
    } else if row_resp.clicked() && !sw_resp.hovered() {
        *value = !*value;
        true
    } else {
        false
    }
}

fn modal_menu_row(
    ui: &mut Ui,
    width: f32,
    icon: Icon,
    label: &str,
    right_value: Option<&str>,
    icon_color: Color32,
    pal: TgPalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, pal.hover_row);
    }
    paint_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 32.0, rect.center().y), Vec2::splat(19.0)),
        icon,
        icon_color,
    );
    ui.painter().text(
        pos2(rect.left() + 62.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        if icon_color == pal.accent {
            pal.accent
        } else {
            pal.text_primary
        },
    );
    if let Some(val) = right_value {
        ui.painter().text(
            pos2(rect.right() - 20.0, rect.center().y),
            Align2::RIGHT_CENTER,
            val,
            FontId::proportional(13.0),
            pal.accent,
        );
    }
    resp
}

fn profile_field(
    ui: &mut Ui,
    value: &str,
    caption: &str,
    value_color: Color32,
    pal: TgPalette,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(value).size(13.8).color(value_color));
        ui.label(RichText::new(caption).size(11.8).color(pal.text_secondary));
    });
}

fn recessed_band(ui: &mut Ui, width: f32, height: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
}

fn draw_hairline(ui: &mut Ui, width: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
}

fn apply_theme(ctx: &egui::Context, night: bool) {
    let pal = TgPalette::for_night(night);
    let mut visuals = if night {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.window_fill = pal.sidebar_bg;
    visuals.panel_fill = pal.sidebar_bg;
    visuals.extreme_bg_color = pal.search_fill;
    visuals.selection.bg_fill = pal.switch_on;
    visuals.hyperlink_color = pal.accent;
    visuals.widgets.inactive.bg_fill = pal.search_fill;
    visuals.widgets.hovered.bg_fill = pal.hover_row;
    visuals.widgets.active.bg_fill = pal.switch_on;
    ctx.set_visuals(visuals);
}

fn avatar_color_for(peer_id: i64) -> Color32 {
    const PALETTE: [Color32; 7] = [
        Color32::from_rgb(225, 112, 118), // Telegram Coral
        Color32::from_rgb(250, 167, 116), // Telegram Peach
        Color32::from_rgb(166, 149, 231), // Telegram Lavender
        Color32::from_rgb(123, 200, 98),  // Telegram Green
        Color32::from_rgb(101, 170, 221), // Telegram Sky
        Color32::from_rgb(110, 201, 203), // Telegram Teal
        Color32::from_rgb(238, 122, 174), // Telegram Pink
    ];
    let idx = (peer_id.unsigned_abs() as usize) % PALETTE.len();
    PALETTE[idx]
}

fn sender_color_for(name: &str) -> Color32 {
    let mut hash: u64 = 5381;
    for b in name.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(b as u64);
    }
    avatar_color_for(hash as i64)
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}
