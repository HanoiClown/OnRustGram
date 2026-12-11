use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use egui::{
    Align, Align2, Area, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Order,
    Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2, pos2,
};
use tokio::sync::mpsc;

use crate::demo::{demo_calls, demo_contacts, seed_demo_sandbox};
use crate::i18n::strings;
use crate::icons::{
    Icon, icon_button, paint_call_arrow, paint_icon, paint_qr_code, telegram_switch,
};
use crate::models::{
    AppConfig, AuthStage, CallLogEntry, ChatKind, ChatSummary, ContactEntry, StoredMessage,
    dc_location_label, format_time_full, format_time_hms, format_time_short, initials_for,
    now_unix,
};
use crate::session::FileSession;
use crate::storage::ArchiveStore;
use crate::telegram::{BackendCommand, BackendEvent, spawn_telegram_backend};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    Main,
    OnRustGram,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveModal {
    None,
    Settings(SettingsPage),
    Profile,
    Contacts,
    Calls,
    Auth,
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
    store: ArchiveStore,
    data_dir: PathBuf,
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
    evt_rx: mpsc::UnboundedReceiver<BackendEvent>,

    auth_stage: AuthStage,

    // Navigation & modals
    drawer_open: bool,
    drawer_accounts_expanded: bool,
    viewing_archive: bool,
    active_modal: ActiveModal,

    // Auth form inputs
    auth_use_phone: bool,
    show_api_override: bool,
    auth_error: Option<String>,
    code_input: String,
    password_input: String,
    editing_bio: bool,

    // Data
    chats: Vec<ChatSummary>,
    selected_chat_id: Option<i64>,
    messages_by_chat: HashMap<i64, Vec<StoredMessage>>,
    expanded_edit_history: HashSet<(i64, i32)>,
    contacts: Vec<ContactEntry>,
    calls: Vec<CallLogEntry>,

    // Search & filters
    chat_search: String,
    contacts_search: String,
    message_search: String,
    show_chat_search_bar: bool,
    show_deleted_only: bool,
    composer_text: String,
    reply_to_msg: Option<(i32, String)>,

    // Sandbox simulator counter
    demo_next_msg_id: i32,

    // Toast / status
    toast: Option<(String, bool)>,
    stats_total: usize,
    stats_deleted: usize,
    stats_edited: usize,
}

impl OnRustGramApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        runtime: tokio::runtime::Runtime,
        store: ArchiveStore,
        data_dir: PathBuf,
    ) -> Self {
        let config = store.load_config().unwrap_or_default();
        let session_path = data_dir.join("telegram_session.json");
        let has_saved_session = FileSession::load_or_create(&session_path).has_saved_auth();

        let (cmd_tx, evt_rx) = spawn_telegram_backend(
            &runtime,
            store.clone(),
            session_path,
            config.ghost.clone(),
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
        } else if chats.is_empty() || !chats.iter().any(ChatSummary::is_archived) {
            // Seed sandbox data (also upgrades older local demo DBs to include the real Archive folder)
            if let Ok(seeded) = seed_demo_sandbox(&store) {
                chats = seeded;
            }
        }

        let mut messages_by_chat = HashMap::new();
        for c in &chats {
            if let Ok(msgs) = store.get_messages(c.peer_id) {
                messages_by_chat.insert(c.peer_id, msgs);
            }
        }
        let (stats_total, stats_deleted, stats_edited) = store.stats().unwrap_or((0, 0, 0));

        let mut expanded_edit_history = HashSet::new();
        expanded_edit_history.insert((900_001, 104));

        apply_theme(&cc.egui_ctx, config.night_mode);

        Self {
            _runtime: runtime,
            store,
            data_dir,
            config,
            cmd_tx,
            evt_rx,
            auth_stage,
            drawer_open: false,
            drawer_accounts_expanded: true,
            viewing_archive: false,
            active_modal: ActiveModal::None,
            auth_use_phone: false,
            show_api_override: false,
            auth_error: None,
            code_input: String::new(),
            password_input: String::new(),
            editing_bio: false,
            chats,
            // Start cleanly with no chat selected — matching Telegram Desktop's initial state!
            selected_chat_id: None,
            messages_by_chat,
            expanded_edit_history,
            contacts: demo_contacts(),
            calls: demo_calls(),
            chat_search: String::new(),
            contacts_search: String::new(),
            message_search: String::new(),
            show_chat_search_bar: false,
            show_deleted_only: false,
            composer_text: String::new(),
            reply_to_msg: None,
            demo_next_msg_id: 700,
            toast: None,
            stats_total,
            stats_deleted,
            stats_edited,
        }
    }

    fn palette(&self) -> TgPalette {
        TgPalette::for_night(self.config.night_mode)
    }

    fn current_account_display(&self) -> (String, String, String, i64, i32) {
        match &self.auth_stage {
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
        }
    }

    fn drain_backend_events(&mut self) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                BackendEvent::AuthChanged(stage) => {
                    if matches!(stage, AuthStage::Authorized { .. }) {
                        self.active_modal = ActiveModal::None;
                        self.toast = None;
                        self.auth_error = None;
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
                    self.toast = Some((msg, false));
                }
                BackendEvent::Error(err) => {
                    if err.contains("API_ID") || err.contains("my.telegram.org") {
                        self.show_api_override = true;
                    }
                    if self.active_modal == ActiveModal::Auth {
                        self.auth_error = Some(err);
                    } else {
                        self.toast = Some((err, true));
                    }
                }
                BackendEvent::DialogsUpdated(chats) => {
                    self.chats = chats;
                }
                BackendEvent::ContactsUpdated(contacts) => {
                    self.contacts = contacts;
                }
                BackendEvent::MessagesUpdated { chat_id, messages } => {
                    self.messages_by_chat.insert(chat_id, messages);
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

    fn persist_config(&mut self, ctx: &egui::Context) {
        apply_theme(ctx, self.config.night_mode);
        let zoom = if self.config.default_scale {
            1.0
        } else {
            (self.config.scale_percent as f32 / 100.0).clamp(0.75, 1.5)
        };
        ctx.set_zoom_factor(zoom);
        let _ = self.store.save_config(&self.config);
        let _ = self
            .cmd_tx
            .send(BackendCommand::UpdateGhostSettings(self.config.ghost.clone()));
    }

    fn select_chat(&mut self, chat: ChatSummary) {
        let chat_id = chat.peer_id;
        self.selected_chat_id = Some(chat_id);
        self.reply_to_msg = None;

        if let Ok(local_msgs) = self.store.get_messages(chat_id) {
            self.messages_by_chat.insert(chat_id, local_msgs);
        }

        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
            let _ = self.cmd_tx.send(BackendCommand::LoadMessages { chat });
        } else if !self.config.ghost.suppress_read_receipts() {
            let _ = self.store.clear_unread(chat_id);
            self.refresh_local_state();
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

    fn send_current_message(&mut self) {
        let text = self.composer_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(chat) = self.selected_chat() else {
            return;
        };
        let reply_to = self.reply_to_msg.as_ref().map(|(id, _)| *id);
        self.composer_text.clear();
        self.reply_to_msg = None;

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
                let msg = StoredMessage {
                    chat_id: chat.peer_id,
                    msg_id: self.demo_next_msg_id,
                    sender_name: "You".into(),
                    sender_id: Some(1),
                    text,
                    media_badge: None,
                    timestamp: now_unix(),
                    is_outgoing: true,
                    reply_to_msg_id: reply_to,
                    is_deleted: false,
                    deleted_at: None,
                    edit_history: vec![],
                };
                let _ = self
                    .store
                    .upsert_message(msg, self.config.ghost.save_edit_history);
                self.refresh_local_state();
            }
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
            media_badge: None,
            timestamp: now_unix(),
            is_outgoing: false,
            reply_to_msg_id: None,
            is_deleted: false,
            deleted_at: None,
            edit_history: vec![],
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
                                        ui.add(
                                            TextEdit::singleline(&mut self.chat_search)
                                                .frame(Frame::NONE)
                                                .hint_text(
                                                    RichText::new(tr.search)
                                                        .color(pal.text_secondary),
                                                )
                                                .desired_width(f32::INFINITY),
                                        );
                                    });
                            });
                        });
                }

                let query = self.chat_search.trim().to_lowercase();
                let source_list: &[ChatSummary] = if self.viewing_archive {
                    &archived_chats
                } else if !query.is_empty() {
                    &self.chats
                } else {
                    &main_chats
                };

                let filtered: Vec<ChatSummary> = source_list
                    .iter()
                    .filter(|c| {
                        query.is_empty()
                            || c.title.to_lowercase().contains(&query)
                            || c.username
                                .as_deref()
                                .unwrap_or("")
                                .to_lowercase()
                                .contains(&query)
                            || c.last_message_preview.to_lowercase().contains(&query)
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

                        for chat in filtered {
                            let is_selected = self.selected_chat_id == Some(chat.peer_id);
                            let resp = self.paint_dialog_row(ui, &chat, is_selected, pal);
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
        } else {
            painter.circle_filled(av_center, 22.0, avatar_color_for(chat.peer_id));
            painter.text(
                av_center,
                Align2::CENTER_CENTER,
                initials_for(&chat.title),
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

        // Second line: optional blue sender prefix + preview
        let mut preview_x = rect.left() + 68.0;
        if let Some(prefix) = &chat.last_sender_prefix {
            let ptxt = format!("{prefix}: ");
            let galley = painter.layout_no_wrap(
                ptxt.clone(),
                FontId::proportional(12.5),
                if selected { Color32::WHITE } else { pal.accent },
            );
            let pw = galley.size().x;
            painter.galley(pos2(preview_x, rect.top() + 35.0), galley, Color32::WHITE);
            preview_x += pw;
        }

        let preview_avail = (rect.right() - 56.0 - preview_x).max(40.0);
        let preview_max = (preview_avail / 6.8).clamp(8.0, 42.0) as usize;
        painter.text(
            pos2(preview_x, rect.top() + 35.0),
            Align2::LEFT_TOP,
            truncate_str(&chat.last_message_preview, preview_max),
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
                // Optional toast bar at top of canvas
                if let Some((msg, is_err)) = self.toast.clone() {
                    let bg = if is_err {
                        Color32::from_rgb(132, 34, 48)
                    } else {
                        pal.active_row
                    };
                    Frame::new()
                        .fill(bg)
                        .inner_margin(Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(msg).size(12.0).color(Color32::WHITE),
                                    )
                                    .wrap(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(
                                        ui,
                                        Icon::Close,
                                        20.0,
                                        Color32::from_rgb(220, 230, 240),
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
                                let base_sub = match (active_chat.kind, active_chat.member_count) {
                                    (ChatKind::Group, Some(n)) => {
                                        format!("{n} {}", tr.members_suffix)
                                    }
                                    (ChatKind::Channel, Some(n)) => {
                                        format!("{n} {}", tr.subscribers_suffix)
                                    }
                                    _ if self.config.ghost.ghost_mode => {
                                        tr.ghost_offline.to_string()
                                    }
                                    _ => tr.online.to_string(),
                                };
                                let sub = if active_chat.deleted_count > 0
                                    || active_chat.edited_count > 0
                                {
                                    format!(
                                        "{base_sub} · {} deleted · {} edited",
                                        active_chat.deleted_count, active_chat.edited_count
                                    )
                                } else {
                                    base_sub
                                };
                                ui.label(
                                    RichText::new(sub)
                                        .size(12.0)
                                        .color(
                                            if active_chat.kind == ChatKind::User
                                                && self.config.ghost.ghost_mode
                                            {
                                                pal.accent
                                            } else {
                                                pal.text_secondary
                                            },
                                        ),
                                );
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(
                                    ui,
                                    Icon::DotsVertical,
                                    28.0,
                                    pal.icon_muted,
                                    pal.text_primary,
                                )
                                .on_hover_text(tr.export_archive)
                                .clicked()
                                {
                                    self.export_chat(active_chat.peer_id);
                                }

                                // Archive / Unarchive chat icon button
                                let arch_tip = if active_chat.is_archived() {
                                    tr.unarchive_chat
                                } else {
                                    tr.archive_chat
                                };
                                if icon_button(
                                    ui,
                                    Icon::ArchiveBox,
                                    28.0,
                                    if active_chat.is_archived() {
                                        pal.accent
                                    } else {
                                        pal.icon_muted
                                    },
                                    pal.text_primary,
                                )
                                .on_hover_text(arch_tip)
                                .clicked()
                                {
                                    self.set_chat_archived(
                                        active_chat.clone(),
                                        !active_chat.is_archived(),
                                    );
                                }

                                // Deleted-only filter icon
                                let del_color = if self.show_deleted_only {
                                    Color32::from_rgb(239, 91, 91)
                                } else {
                                    pal.icon_muted
                                };
                                if icon_button(
                                    ui,
                                    Icon::Trash,
                                    28.0,
                                    del_color,
                                    Color32::from_rgb(239, 91, 91),
                                )
                                .on_hover_text(tr.deleted_only)
                                .clicked()
                                {
                                    self.show_deleted_only = !self.show_deleted_only;
                                }

                                // Manual mark-read icon when Ghost Mode suppresses read receipts
                                if self.config.ghost.suppress_read_receipts() {
                                    if icon_button(
                                        ui,
                                        Icon::DoubleCheck,
                                        28.0,
                                        pal.accent,
                                        pal.text_primary,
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

                                if icon_button(
                                    ui,
                                    Icon::Search,
                                    28.0,
                                    if self.show_chat_search_bar {
                                        pal.accent
                                    } else {
                                        pal.icon_muted
                                    },
                                    pal.text_primary,
                                )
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

                // Screenshot 1: Pinned Message Banner directly beneath the chat header!
                if let Some(pinned_text) = active_chat.pinned_message.as_deref() {
                    egui::Panel::top("tg_pinned_banner")
                        .show_separator_line(false)
                        .frame(
                            Frame::new()
                                .fill(pal.sidebar_bg)
                                .inner_margin(Margin::symmetric(16, 6))
                                .stroke(Stroke::new(1.0, pal.hairline)),
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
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
                                let avail_chars =
                                    ((ui.available_width() - 48.0) / 6.7).clamp(24.0, 120.0)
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
                            });
                        });
                }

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
                        if let Some((rid, snippet)) = self.reply_to_msg.clone() {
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

                        ui.horizontal(|ui| {
                            if icon_button(
                                ui,
                                Icon::Paperclip,
                                28.0,
                                pal.icon_muted,
                                pal.text_primary,
                            )
                            .clicked()
                            {
                                self.toast = Some((
                                    "File attachments are queued for the next release.".into(),
                                    false,
                                ));
                            }
                            ui.add_space(4.0);
                            let hint = if self.config.ghost.suppress_typing() {
                                tr.write_message_ghost
                            } else {
                                tr.message_placeholder
                            };
                            let input_w = (ui.available_width() - 40.0).max(120.0);
                            let resp = ui.add(
                                TextEdit::singleline(&mut self.composer_text)
                                    .frame(Frame::NONE)
                                    .hint_text(RichText::new(hint).color(pal.text_secondary))
                                    .desired_width(input_w),
                            );
                            let enter =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if icon_button(ui, Icon::Send, 30.0, pal.accent, pal.text_primary)
                                .clicked()
                                || enter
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
                        (!self.show_deleted_only || m.is_deleted)
                            && (mf.is_empty()
                                || m.text.to_lowercase().contains(&mf)
                                || m.sender_name.to_lowercase().contains(&mf)
                                || m.edit_history
                                    .iter()
                                    .any(|r| r.previous_text.to_lowercase().contains(&mf)))
                    })
                    .collect();

                let is_group = active_chat.kind == ChatKind::Group;

                egui::CentralPanel::default()
                    .frame(
                        Frame::new()
                            .fill(pal.chat_canvas)
                            .inner_margin(Margin::symmetric(16, 10)),
                    )
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt(("tg_msgs", active_chat.peer_id))
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let max_w = (ui.available_width() * 0.66).clamp(240.0, 560.0);
                                for msg in &visible {
                                    let align = if msg.is_outgoing {
                                        Align::Max
                                    } else {
                                        Align::Min
                                    };
                                    let fill = if msg.is_deleted {
                                        pal.bubble_deleted
                                    } else if msg.is_outgoing {
                                        pal.bubble_out
                                    } else {
                                        pal.bubble_in
                                    };
                                    let stroke = if msg.is_deleted {
                                        Stroke::new(1.0, Color32::from_rgb(218, 72, 92))
                                    } else {
                                        Stroke::NONE
                                    };
                                    let key = (msg.chat_id, msg.msg_id);
                                    let sender_col = sender_color_for(&msg.sender_name);

                                    let mut render_bubble = |ui: &mut Ui| {
                                        let inner_resp = Frame::new()
                                            .fill(fill)
                                            .stroke(stroke)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::symmetric(11, 7))
                                            .show(ui, |ui| {
                                                ui.set_max_width(max_w);
                                                ui.with_layout(
                                                    Layout::top_down(Align::Min),
                                                    |ui| {
                                                        // Colored sender name for incoming group messages (Screenshot 1)
                                                        if !msg.is_outgoing && is_group {
                                                            ui.label(
                                                                RichText::new(&msg.sender_name)
                                                                    .size(12.5)
                                                                    .strong()
                                                                    .color(sender_col),
                                                            );
                                                        }

                                                        // Quoted reply block with vertical #5EB5F7 left bar (Screenshot 1)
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
                                                            Frame::new()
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
                                                                });
                                                            ui.add_space(3.0);
                                                        }

                                                        if let Some(media) = &msg.media_badge {
                                                            ui.label(
                                                                RichText::new(media)
                                                                    .size(12.0)
                                                                    .color(pal.accent),
                                                            );
                                                        }

                                                        if !msg.text.is_empty() {
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&msg.text)
                                                                        .size(13.6)
                                                                        .color(pal.text_primary),
                                                                )
                                                                .wrap(),
                                                            );
                                                        }

                                                        // Expanded edit history inside bubble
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
                                                                        RichText::new(
                                                                            tr.edit_history_title,
                                                                        )
                                                                        .size(11.0)
                                                                        .strong()
                                                                        .color(Color32::from_rgb(
                                                                            245, 185, 66,
                                                                        )),
                                                                    );
                                                                    for (i, rev) in msg
                                                                        .edit_history
                                                                        .iter()
                                                                        .enumerate()
                                                                    {
                                                                        ui.add(
                                                                            egui::Label::new(
                                                                                RichText::new(format!(
                                                                                    "v{} [{}]: {}",
                                                                                    i + 1,
                                                                                    format_time_full(
                                                                                        rev.edited_at
                                                                                    ),
                                                                                    rev.previous_text
                                                                                ))
                                                                                .size(11.5)
                                                                                .color(
                                                                                    pal.text_secondary,
                                                                                ),
                                                                            )
                                                                            .wrap(),
                                                                        );
                                                                    }
                                                                });
                                                        }

                                                        // Clean Telegram footer: optional DELETED/edited badge + HH:MM:SS + ✓✓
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

                                                            ui.label(
                                                                RichText::new(format_time_hms(
                                                                    msg.timestamp,
                                                                ))
                                                                .size(10.2)
                                                                .color(if msg.is_outgoing {
                                                                    Color32::from_rgb(165, 200, 232)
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

                                        // Right-click bubble context menu (clean Telegram UX)
                                        inner_resp.context_menu(|ui| {
                                            if ui.button(tr.reply).clicked() {
                                                self.reply_to_msg = Some((
                                                    msg.msg_id,
                                                    truncate_str(&msg.text, 44),
                                                ));
                                                ui.close();
                                            }
                                            if ui.button(tr.copy).clicked() {
                                                ui.ctx().copy_text(msg.text.clone());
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
                                    ui.add_space(5.0);
                                }
                            });
                    });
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

        Area::new(Id::unique("tg_drawer_panel"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(drawer_w, screen.height()));
                        ui.set_max_size(Vec2::new(drawer_w, screen.height()));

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
                                if av_resp.clicked() {
                                    self.drawer_open = false;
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

                        // Expandable accounts list (matching Screenshot 2!)
                        if self.drawer_accounts_expanded {
                            // Active account row
                            let (r1, _) = ui.allocate_exact_size(
                                Vec2::new(drawer_w, 40.0),
                                Sense::click(),
                            );
                            let av1 = pos2(r1.left() + 34.0, r1.center().y);
                            ui.painter()
                                .circle_filled(av1, 13.0, avatar_color_for(acc_id));
                            ui.painter().text(
                                av1,
                                Align2::CENTER_CENTER,
                                initials_for(&acc_name),
                                FontId::proportional(9.5),
                                Color32::WHITE,
                            );
                            ui.painter().text(
                                pos2(r1.left() + 62.0, r1.center().y),
                                Align2::LEFT_CENTER,
                                &acc_name,
                                FontId::proportional(13.0),
                                pal.text_primary,
                            );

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
                                self.open_auth_modal();
                            }
                        }

                        draw_hairline(ui, drawer_w, pal.hairline);

                        // My Profile row
                        if drawer_menu_item(ui, drawer_w, Icon::User, tr.my_profile, pal).clicked()
                        {
                            self.drawer_open = false;
                            self.active_modal = ActiveModal::Profile;
                        }

                        draw_hairline(ui, drawer_w, pal.hairline);

                        if drawer_menu_item(ui, drawer_w, Icon::Group, tr.new_group, pal).clicked()
                        {
                            self.drawer_open = false;
                            self.active_modal = ActiveModal::Contacts;
                        }
                        if drawer_menu_item(ui, drawer_w, Icon::Megaphone, tr.new_channel, pal)
                            .clicked()
                        {
                            self.drawer_open = false;
                            self.toast = Some((
                                "Connect your Telegram account to create channels.".into(),
                                false,
                            ));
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
                                                    "Version 0.3.0 x64 – {}",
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

    fn render_active_modal(&mut self, ctx: &egui::Context) {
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
                if resp.clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                    self.active_modal = ActiveModal::None;
                }
            });

        match self.active_modal {
            ActiveModal::None => {}
            ActiveModal::Settings(page) => self.render_settings_modal(ctx, page),
            ActiveModal::Profile => self.render_profile_modal(ctx),
            ActiveModal::Contacts => self.render_contacts_modal(ctx),
            ActiveModal::Calls => self.render_calls_modal(ctx),
            ActiveModal::Auth => self.render_auth_modal(ctx),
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
                                            let _ = icon_button(
                                                ui,
                                                Icon::DotsVertical,
                                                24.0,
                                                pal.icon_muted,
                                                pal.text_primary,
                                            );
                                            let _ = icon_button(
                                                ui,
                                                Icon::Search,
                                                24.0,
                                                pal.icon_muted,
                                                pal.text_primary,
                                            );
                                        }
                                    });
                                });
                            });

                        ScrollArea::vertical()
                            .id_salt("tg_settings_scroll")
                            .max_height(max_h - 54.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;

                                match page {
                                    SettingsPage::Main => {
                                        // Profile card block (exact Screenshot 3!)
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(20, 10))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let (av, _) = ui.allocate_exact_size(
                                                        Vec2::splat(60.0),
                                                        Sense::hover(),
                                                    );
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
                                                            let _ = icon_button(
                                                                ui,
                                                                Icon::Qr,
                                                                24.0,
                                                                pal.accent,
                                                                pal.text_primary,
                                                            );
                                                        },
                                                    );
                                                });
                                            });

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        // Highlighted ★ OnRustGram Settings row
                                        if modal_menu_row(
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

                                        // Standard Telegram settings rows
                                        if modal_menu_row(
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
                                        let _ = modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Bell,
                                            tr.notifications,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        );
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Lock,
                                            tr.privacy_security,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::OnRustGram);
                                        }
                                        if modal_menu_row(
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
                                            self.config.night_mode = !self.config.night_mode;
                                            config_changed = true;
                                        }
                                        let _ = modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Folder,
                                            tr.chat_folders,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        );
                                        if modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            tr.advanced,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        )
                                        .clicked()
                                        {
                                            self.active_modal =
                                                ActiveModal::Settings(SettingsPage::OnRustGram);
                                        }
                                        let _ = modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Speaker,
                                            tr.speakers_camera,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        );
                                        let _ = modal_menu_row(
                                            ui,
                                            modal_w,
                                            Icon::Battery,
                                            tr.battery_animations,
                                            None,
                                            pal.icon_muted,
                                            pal,
                                        );
                                        if modal_menu_row(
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
                                            self.config.language = self.config.language.toggle();
                                            config_changed = true;
                                        }

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        // Default interface scale toggle + slider (exact Screenshot 3!)
                                        if drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Eye,
                                            tr.default_scale,
                                            &mut self.config.default_scale,
                                            pal,
                                        ) {
                                            config_changed = true;
                                        }
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(22, 8))
                                            .show(ui, |ui| {
                                                ui.spacing_mut().slider_width = modal_w - 100.0;
                                                ui.horizontal(|ui| {
                                                    let slider = egui::Slider::new(
                                                        &mut self.config.scale_percent,
                                                        75..=150,
                                                    )
                                                    .show_value(false)
                                                    .step_by(5.0);
                                                    ui.add_enabled_ui(
                                                        !self.config.default_scale,
                                                        |ui| {
                                                            if ui.add(slider).changed() {
                                                                config_changed = true;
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
                                                                        self.config.scale_percent
                                                                    }
                                                                ))
                                                                .size(12.5)
                                                                .color(pal.accent),
                                                            );
                                                        },
                                                    );
                                                });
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
                                            "Ghost Mode (Master)",
                                            &mut self.config.ghost.ghost_mode,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::DoubleCheck,
                                            "Don't send read receipts",
                                            &mut self.config.ghost.dont_read_messages,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Pencil,
                                            "Don't send typing status",
                                            &mut self.config.ghost.dont_send_typing,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Moon,
                                            "Stay offline on Telegram",
                                            &mut self.config.ghost.stay_offline,
                                            pal,
                                        );

                                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Trash,
                                            "Save deleted messages (Anti-Delete)",
                                            &mut self.config.ghost.save_deleted_messages,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::ArchiveBox,
                                            "Save edit history revisions",
                                            &mut self.config.ghost.save_edit_history,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Eye,
                                            "Show [DELETED] badge",
                                            &mut self.config.ghost.show_deleted_mark,
                                            pal,
                                        );
                                        config_changed |= drawer_toggle_item(
                                            ui,
                                            modal_w,
                                            Icon::Sliders,
                                            "Show Edit History button",
                                            &mut self.config.ghost.show_edit_history_badges,
                                            pal,
                                        );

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
                                            });
                                    }

                                    SettingsPage::About => {
                                        Frame::new()
                                            .inner_margin(Margin::symmetric(22, 16))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("OnRustGram v0.3.0")
                                                        .size(16.0)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                ui.add_space(6.0);
                                                ui.label(
                                                    RichText::new(
                                                        "Pure-Rust desktop Telegram client built with grammers (MTProto), redb (ACID archive), and egui/eframe.",
                                                    )
                                                    .size(13.0)
                                                    .color(pal.text_secondary),
                                                );
                                                ui.add_space(10.0);
                                                ui.label(
                                                    RichText::new(
                                                        "License: GNU General Public License v3.0 (GPL-3.0-or-later).",
                                                    )
                                                    .size(12.5)
                                                    .color(pal.accent),
                                                );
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
        let modal_w = 390.0;
        let (acc_name, acc_user, acc_phone, acc_id, dc_id) = self.current_account_display();
        let mut config_changed = false;

        Area::new(Id::unique("tg_profile_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(pal.sidebar_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);

                        // Top-right edit pencil + close X
                        Frame::new()
                            .inner_margin(Margin::symmetric(14, 12))
                            .show(ui, |ui| {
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
                                    if icon_button(
                                        ui,
                                        Icon::Pencil,
                                        24.0,
                                        if self.editing_bio {
                                            pal.accent
                                        } else {
                                            pal.icon_muted
                                        },
                                        pal.text_primary,
                                    )
                                    .clicked()
                                    {
                                        self.editing_bio = !self.editing_bio;
                                    }
                                });

                                // Centered 80px avatar + name + online status
                                ui.vertical_centered(|ui| {
                                    let (av, _) = ui.allocate_exact_size(
                                        Vec2::splat(80.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        av.center(),
                                        40.0,
                                        avatar_color_for(acc_id),
                                    );
                                    ui.painter().text(
                                        av.center(),
                                        Align2::CENTER_CENTER,
                                        initials_for(&acc_name),
                                        FontId::proportional(26.0),
                                        Color32::WHITE,
                                    );
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(&acc_name)
                                            .size(16.0)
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
                                ui.add_space(8.0);
                            });

                        // Subtle status card strip (like Screenshot 4's music/status bar)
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
                                        Icon::Ghost,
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
                                                "Ghost Mode: {} · Anti-Delete: {}",
                                                if self.config.ghost.ghost_mode { "ON" } else { "OFF" },
                                                if self.config.ghost.save_deleted_messages {
                                                    "ON"
                                                } else {
                                                    "OFF"
                                                }
                                            ))
                                            .size(11.5)
                                            .color(pal.text_secondary),
                                        );
                                    });
                                });
                            });

                        // Info fields: Phone, Bio, @username + QR, User ID + DC location
                        Frame::new()
                            .inner_margin(Margin::symmetric(22, 14))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 12.0;

                                profile_field(ui, &acc_phone, tr.phone_label, pal.text_primary, pal);

                                if self.editing_bio {
                                    ui.vertical(|ui| {
                                        if ui
                                            .add(
                                                TextEdit::singleline(&mut self.config.bio)
                                                    .desired_width(modal_w - 44.0),
                                            )
                                            .changed()
                                        {
                                            config_changed = true;
                                        }
                                        ui.label(
                                            RichText::new(tr.bio_label)
                                                .size(11.5)
                                                .color(pal.text_secondary),
                                        );
                                    });
                                } else {
                                    profile_field(
                                        ui,
                                        &self.config.bio,
                                        tr.bio_label,
                                        pal.text_primary,
                                        pal,
                                    );
                                }

                                ui.horizontal(|ui| {
                                    profile_field(ui, &acc_user, tr.username_label, pal.accent, pal);
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = icon_button(
                                            ui,
                                            Icon::Qr,
                                            22.0,
                                            pal.accent,
                                            pal.text_primary,
                                        );
                                    });
                                });

                                ui.horizontal(|ui| {
                                    profile_field(
                                        ui,
                                        &acc_id.to_string(),
                                        dc_location_label(dc_id),
                                        pal.accent,
                                        pal,
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let _ = icon_button(
                                            ui,
                                            Icon::Calendar,
                                            22.0,
                                            pal.accent,
                                            pal.text_primary,
                                        );
                                    });
                                });
                            });

                        recessed_band(ui, modal_w, 8.0, pal.recessed_band);

                        let del_label = self.stats_deleted.to_string();
                        if modal_menu_row(
                            ui,
                            modal_w,
                            Icon::Gift,
                            tr.archived_count_label,
                            Some(&del_label),
                            pal.icon_muted,
                            pal,
                        )
                        .clicked()
                        {
                            self.active_modal = ActiveModal::Settings(SettingsPage::OnRustGram);
                        }

                        draw_hairline(ui, modal_w, pal.hairline);

                        Frame::new()
                            .inner_margin(Margin::symmetric(20, 26))
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(tr.stories_placeholder)
                                            .size(12.5)
                                            .color(pal.accent),
                                    );
                                });
                            });
                    });
            });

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
                                        let _ = icon_button(
                                            ui,
                                            Icon::Sort,
                                            24.0,
                                            pal.icon_muted,
                                            pal.text_primary,
                                        );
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
                        let list: Vec<ContactEntry> = self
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
                                        self.open_auth_modal();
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
                                }
                            });

                        draw_hairline(ui, modal_w, pal.hairline);

                        // Close button bottom-right
                        Frame::new()
                            .inner_margin(Margin::symmetric(18, 12))
                            .show(ui, |ui| {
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
                                        let _ = self.store.save_config(&self.config);
                                        self.start_qr_login();
                                    }
                                });
                            }
                        }
                    });
            });
    }
}

impl eframe::App for OnRustGramApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.drain_backend_events();
        self.render_sidebar(ui);
        self.render_main_pane(ui);
        let ctx = ui.ctx().clone();
        self.render_drawer(&ctx);
        self.render_active_modal(&ctx);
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
