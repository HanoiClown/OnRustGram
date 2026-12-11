use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Vec2,
};
use tokio::sync::mpsc;

use crate::demo::seed_demo_sandbox;
use crate::models::{
    AccentTheme, AppConfig, AuthStage, ChatSummary, StoredMessage, format_time_full,
    format_time_short, initials_for, now_unix,
};
use crate::session::FileSession;
use crate::storage::ArchiveStore;
use crate::telegram::{BackendCommand, BackendEvent, spawn_telegram_backend};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidebarFilter {
    All,
    Unread,
    HasDeleted,
}

pub struct AyuGramApp {
    _runtime: tokio::runtime::Runtime,
    store: ArchiveStore,
    data_dir: PathBuf,
    config: AppConfig,
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
    evt_rx: mpsc::UnboundedReceiver<BackendEvent>,

    auth_stage: AuthStage,
    has_saved_session: bool,

    // Auth form inputs
    code_input: String,
    password_input: String,
    show_auth_modal: bool,
    show_settings_modal: bool,

    // Chats & messages
    chats: Vec<ChatSummary>,
    selected_chat_id: Option<i64>,
    messages_by_chat: HashMap<i64, Vec<StoredMessage>>,
    expanded_edit_history: HashSet<(i64, i32)>,

    // Filters & composer
    chat_search: String,
    sidebar_filter: SidebarFilter,
    message_search: String,
    show_deleted_only: bool,
    composer_text: String,
    reply_to_msg: Option<(i32, String)>,

    // Demo simulator counter
    demo_next_msg_id: i32,

    // Status & metrics
    status_line: String,
    error_banner: Option<String>,
    stats_total: usize,
    stats_deleted: usize,
    stats_edited: usize,
}

impl AyuGramApp {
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
        let mut auth_stage = AuthStage::Disconnected;
        let mut show_auth_modal = false;

        // If user already has a saved Telegram session + api_id, auto-connect silently.
        if has_saved_session {
            if let Ok(api_id) = config.api_id.trim().parse::<i32>() {
                let _ = cmd_tx.send(BackendCommand::Connect {
                    api_id,
                    api_hash: config.api_hash.clone(),
                    phone: config.phone.clone(),
                });
                auth_stage = AuthStage::Connecting("Restoring saved MTProto session...".into());
            }
        } else if chats.is_empty() {
            // Seed the interactive Demo Sandbox on first launch so the app is immediately
            // functional and showcases Ghost Mode, Anti-Delete, and Edit History right away.
            if let Ok(seeded) = seed_demo_sandbox(&store) {
                chats = seeded;
            }
            auth_stage = AuthStage::DemoMode;
        } else {
            auth_stage = AuthStage::DemoMode;
        }

        let selected_chat_id = chats.first().map(|c| c.peer_id);
        let mut messages_by_chat = HashMap::new();
        for c in &chats {
            if let Ok(msgs) = store.get_messages(c.peer_id) {
                messages_by_chat.insert(c.peer_id, msgs);
            }
        }
        let (stats_total, stats_deleted, stats_edited) = store.stats().unwrap_or((0, 0, 0));

        // Expand the demo edited message by default so edit history is immediately visible.
        let mut expanded_edit_history = HashSet::new();
        expanded_edit_history.insert((900_001, 104));

        apply_dark_theme(&cc.egui_ctx, config.accent);

        if auth_stage == AuthStage::Disconnected {
            show_auth_modal = true;
        }

        Self {
            _runtime: runtime,
            store,
            data_dir,
            config,
            cmd_tx,
            evt_rx,
            auth_stage,
            has_saved_session,
            code_input: String::new(),
            password_input: String::new(),
            show_auth_modal,
            show_settings_modal: false,
            chats,
            selected_chat_id,
            messages_by_chat,
            expanded_edit_history,
            chat_search: String::new(),
            sidebar_filter: SidebarFilter::All,
            message_search: String::new(),
            show_deleted_only: false,
            composer_text: String::new(),
            reply_to_msg: None,
            demo_next_msg_id: 500,
            status_line:
                "AyuGram RS ready — Ghost Mode & Anti-Delete active. Click 'Connect Telegram' to sign into your account."
                    .into(),
            error_banner: None,
            stats_total,
            stats_deleted,
            stats_edited,
        }
    }

    fn drain_backend_events(&mut self) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                BackendEvent::AuthChanged(stage) => {
                    if matches!(stage, AuthStage::Authorized { .. }) {
                        self.show_auth_modal = false;
                        self.has_saved_session = true;
                        self.error_banner = None;
                    }
                    self.auth_stage = stage;
                }
                BackendEvent::Status(msg) => {
                    self.status_line = msg;
                }
                BackendEvent::Error(err) => {
                    self.error_banner = Some(err);
                }
                BackendEvent::DialogsUpdated(chats) => {
                    self.chats = chats;
                    if self.selected_chat_id.is_none() {
                        if let Some(first) = self.chats.first().cloned() {
                            self.select_chat(first);
                        }
                    }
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

    fn save_config_and_sync_ghost(&mut self, ctx: &egui::Context) {
        apply_dark_theme(ctx, self.config.accent);
        if let Err(err) = self.store.save_config(&self.config) {
            self.error_banner = Some(format!("Failed to save config: {err}"));
        }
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
            AuthStage::DemoMode | AuthStage::Disconnected => {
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
                self.status_line = if self.config.ghost.suppress_typing() {
                    "Sent message (Ghost Mode: typing indicator suppressed).".into()
                } else {
                    "Sent message.".into()
                };
            }
            _ => {}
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
                "Live test message #{id}: try clicking 'Edit Last' or 'Delete Last' to see AyuGram RS archive it!"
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
        self.status_line = format!("Simulated incoming message #{id} in '{}'.", chat.title);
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
        let rev_num = target.edit_history.len() + 1;
        target.text = format!(
            "{} [edited v{} at {}]",
            target
                .text
                .split(" [edited v")
                .next()
                .unwrap_or(&target.text),
            rev_num + 1,
            format_time_short(now_unix())
        );
        let msg_id = target.msg_id;
        let _ = self
            .store
            .upsert_message(target, self.config.ghost.save_edit_history);
        self.expanded_edit_history.insert((chat.peer_id, msg_id));
        self.refresh_local_state();
        self.status_line = format!(
            "Edit History captured revision #{rev_num} for message #{msg_id}!"
        );
    }

    fn demo_simulate_delete_last(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };
        let Some(msgs) = self.messages_by_chat.get(&chat.peer_id) else {
            return;
        };
        let Some(target) = msgs.iter().rev().find(|m| !m.is_deleted).cloned() else {
            self.status_line = "No non-deleted messages left in this chat to simulate deletion.".into();
            return;
        };
        let channel_arg = if chat.kind == crate::models::ChatKind::Channel {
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
        self.status_line = if self.config.ghost.save_deleted_messages {
            format!(
                "Anti-Delete preserved message #{} locally after simulated remote deletion!",
                target.msg_id
            )
        } else {
            format!(
                "Anti-Delete is OFF — message #{} was removed locally.",
                target.msg_id
            )
        };
    }

    fn export_active_chat(&mut self) {
        let Some(chat) = self.selected_chat() else {
            return;
        };
        let export_dir = self.data_dir.join("exports");
        let _ = std::fs::create_dir_all(&export_dir);
        let file = export_dir.join(format!("chat_{}_{}.json", chat.peer_id, now_unix()));
        match self.store.export_chat_json(chat.peer_id, &file) {
            Ok(count) => {
                self.status_line = format!(
                    "Exported {count} messages (including deleted & edit history) to {}",
                    file.display()
                );
            }
            Err(err) => {
                self.error_banner = Some(format!("Export failed: {err}"));
            }
        }
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui) {
        let accent = self.config.accent.color();
        let mut config_changed = false;

        egui::Panel::top("top_bar")
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(17, 20, 28))
                    .inner_margin(Margin::symmetric(14, 10))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(35, 41, 56))),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("AyuGram RS")
                            .font(FontId::proportional(18.0))
                            .strong()
                            .color(accent),
                    );
                    ui.label(
                        RichText::new("v0.1 · Pure Rust MTProto")
                            .size(11.5)
                            .color(Color32::from_rgb(140, 152, 175)),
                    );

                    ui.separator();

                    // Master Ghost Mode toggle pill
                    let ghost_on = self.config.ghost.ghost_mode;
                    let ghost_fill = if ghost_on {
                        accent
                    } else {
                        Color32::from_rgb(42, 48, 62)
                    };
                    let ghost_label = if ghost_on {
                        "GHOST MODE: ON"
                    } else {
                        "GHOST MODE: OFF"
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(ghost_label)
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ghost_fill)
                            .corner_radius(CornerRadius::same(14)),
                        )
                        .on_hover_text("Master toggle for Ghost Mode (read receipts, typing, online presence)")
                        .clicked()
                    {
                        self.config.ghost.ghost_mode = !self.config.ghost.ghost_mode;
                        config_changed = true;
                    }

                    // Individual quick pills
                    if toggle_pill(
                        ui,
                        "No Read",
                        self.config.ghost.suppress_read_receipts(),
                        Color32::from_rgb(30, 64, 110),
                        "Never send read receipts when opening chats",
                    ) {
                        self.config.ghost.dont_read_messages = !self.config.ghost.dont_read_messages;
                        if self.config.ghost.dont_read_messages {
                            self.config.ghost.ghost_mode = true;
                        }
                        config_changed = true;
                    }

                    if toggle_pill(
                        ui,
                        "No Typing",
                        self.config.ghost.suppress_typing(),
                        Color32::from_rgb(30, 64, 110),
                        "Suppress typing status broadcasts",
                    ) {
                        self.config.ghost.dont_send_typing = !self.config.ghost.dont_send_typing;
                        if self.config.ghost.dont_send_typing {
                            self.config.ghost.ghost_mode = true;
                        }
                        config_changed = true;
                    }

                    if toggle_pill(
                        ui,
                        "Offline",
                        self.config.ghost.enforce_offline(),
                        Color32::from_rgb(30, 64, 110),
                        "Keep account presence offline",
                    ) {
                        self.config.ghost.stay_offline = !self.config.ghost.stay_offline;
                        if self.config.ghost.stay_offline {
                            self.config.ghost.ghost_mode = true;
                        }
                        config_changed = true;
                    }

                    if toggle_pill(
                        ui,
                        "Anti-Delete",
                        self.config.ghost.save_deleted_messages,
                        Color32::from_rgb(125, 35, 52),
                        "Preserve remotely deleted messages in local redb archive",
                    ) {
                        self.config.ghost.save_deleted_messages =
                            !self.config.ghost.save_deleted_messages;
                        config_changed = true;
                    }

                    if toggle_pill(
                        ui,
                        "Edit Log",
                        self.config.ghost.save_edit_history,
                        Color32::from_rgb(132, 84, 24),
                        "Archive every previous revision of edited messages",
                    ) {
                        self.config.ghost.save_edit_history = !self.config.ghost.save_edit_history;
                        config_changed = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new("Settings")
                                    .fill(Color32::from_rgb(34, 40, 54))
                                    .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            self.show_settings_modal = !self.show_settings_modal;
                        }

                        let (auth_btn_text, auth_btn_color) = match &self.auth_stage {
                            AuthStage::Authorized { user_name, .. } => (
                                format!("Connected: {user_name}"),
                                Color32::from_rgb(20, 96, 68),
                            ),
                            AuthStage::Connecting(_) => (
                                "Connecting...".to_string(),
                                Color32::from_rgb(120, 88, 22),
                            ),
                            AuthStage::AwaitingCode { .. } | AuthStage::AwaitingPassword { .. } => (
                                "Complete Login...".to_string(),
                                Color32::from_rgb(156, 86, 22),
                            ),
                            AuthStage::DemoMode => (
                                "Connect Telegram".to_string(),
                                accent,
                            ),
                            AuthStage::Disconnected => (
                                "Sign In to Telegram".to_string(),
                                accent,
                            ),
                        };

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(auth_btn_text)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(auth_btn_color)
                                .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            self.show_auth_modal = true;
                        }
                    });
                });
            });

        if config_changed {
            self.save_config_and_sync_ghost(ui.ctx());
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        let accent = self.config.accent.color();
        let mut newly_selected: Option<ChatSummary> = None;

        egui::Panel::left("chat_sidebar")
            .resizable(true)
            .default_size(310.0)
            .min_size(250.0)
            .max_size(430.0)
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(21, 25, 35))
                    .inner_margin(Margin::symmetric(10, 10))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(35, 41, 56))),
            )
            .show(ui, |ui| {
                // Mode banner
                if self.auth_stage == AuthStage::DemoMode {
                    Frame::new()
                        .fill(Color32::from_rgb(34, 30, 56))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(8, 6))
                        .stroke(Stroke::new(1.0, accent))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("LOCAL SANDBOX MODE")
                                    .size(11.0)
                                    .strong()
                                    .color(accent),
                            );
                            ui.label(
                                RichText::new("Testing real redb Anti-Delete & Edit History. Click 'Connect Telegram' for live chats.")
                                    .size(11.0)
                                    .color(Color32::from_rgb(198, 206, 224)),
                            );
                        });
                    ui.add_space(8.0);
                }

                // Search input
                ui.add(
                    TextEdit::singleline(&mut self.chat_search)
                        .hint_text("Search chats or @usernames...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                // Filter tabs
                ui.horizontal(|ui| {
                    for (filter, label) in [
                        (SidebarFilter::All, "All"),
                        (SidebarFilter::Unread, "Unread"),
                        (SidebarFilter::HasDeleted, "Has Deleted"),
                    ] {
                        let active = self.sidebar_filter == filter;
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(11.5)
                                .color(if active { Color32::WHITE } else { Color32::from_rgb(160, 170, 190) }),
                        )
                        .fill(if active {
                            accent
                        } else {
                            Color32::from_rgb(30, 35, 48)
                        })
                        .corner_radius(CornerRadius::same(6));
                        if ui.add(btn).clicked() {
                            self.sidebar_filter = filter;
                        }
                    }

                    if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Sync").clicked() {
                                let _ = self.cmd_tx.send(BackendCommand::LoadDialogs);
                            }
                        });
                    }
                });

                ui.add_space(6.0);
                ui.separator();

                let query = self.chat_search.trim().to_lowercase();
                let filtered: Vec<ChatSummary> = self
                    .chats
                    .iter()
                    .filter(|c| {
                        let matches_query = query.is_empty()
                            || c.title.to_lowercase().contains(&query)
                            || c.username
                                .as_deref()
                                .unwrap_or("")
                                .to_lowercase()
                                .contains(&query);
                        let matches_tab = match self.sidebar_filter {
                            SidebarFilter::All => true,
                            SidebarFilter::Unread => c.unread_count > 0,
                            SidebarFilter::HasDeleted => c.deleted_count > 0,
                        };
                        matches_query && matches_tab
                    })
                    .cloned()
                    .collect();

                // Reserve bottom height for archive metrics footer
                let list_height = (ui.available_height() - 56.0).max(80.0);
                ScrollArea::vertical()
                    .id_salt("chat_list_scroll")
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.add_space(20.0);
                            ui.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new("No matching chats")
                                        .color(Color32::from_rgb(130, 140, 160)),
                                );
                            });
                        }

                        for chat in filtered {
                            let is_selected = self.selected_chat_id == Some(chat.peer_id);
                            let card_bg = if is_selected {
                                Color32::from_rgb(38, 46, 66)
                            } else {
                                Color32::from_rgb(25, 30, 42)
                            };
                            let border = if is_selected {
                                Stroke::new(1.2, accent)
                            } else {
                                Stroke::new(1.0, Color32::from_rgb(33, 39, 52))
                            };

                            let resp = Frame::new()
                                .fill(card_bg)
                                .stroke(border)
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        // Avatar circle
                                        let avatar_color = avatar_color_for(chat.peer_id);
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::splat(36.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            18.0,
                                            avatar_color,
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            initials_for(&chat.title),
                                            FontId::proportional(13.0),
                                            Color32::WHITE,
                                        );

                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&chat.title)
                                                        .strong()
                                                        .size(13.5)
                                                        .color(Color32::from_rgb(235, 240, 250)),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format_time_short(
                                                                chat.last_timestamp,
                                                            ))
                                                            .size(10.5)
                                                            .color(Color32::from_rgb(130, 142, 165)),
                                                        );
                                                    },
                                                );
                                            });

                                            ui.horizontal(|ui| {
                                                let preview = truncate_str(
                                                    &chat.last_message_preview,
                                                    34,
                                                );
                                                ui.label(
                                                    RichText::new(preview)
                                                        .size(11.5)
                                                        .color(Color32::from_rgb(155, 166, 188)),
                                                );
                                            });

                                            ui.horizontal(|ui| {
                                                pill_tag(
                                                    ui,
                                                    chat.kind.badge(),
                                                    Color32::from_rgb(44, 52, 70),
                                                    Color32::from_rgb(175, 188, 212),
                                                );
                                                if chat.unread_count > 0 {
                                                    pill_tag(
                                                        ui,
                                                        &format!("{} unread", chat.unread_count),
                                                        accent,
                                                        Color32::WHITE,
                                                    );
                                                }
                                                if chat.deleted_count > 0 {
                                                    pill_tag(
                                                        ui,
                                                        &format!("{} del", chat.deleted_count),
                                                        Color32::from_rgb(148, 36, 56),
                                                        Color32::WHITE,
                                                    );
                                                }
                                                if chat.edited_count > 0 {
                                                    pill_tag(
                                                        ui,
                                                        &format!("{} ed", chat.edited_count),
                                                        Color32::from_rgb(146, 92, 24),
                                                        Color32::WHITE,
                                                    );
                                                }
                                            });
                                        });
                                    });
                                })
                                .response
                                .interact(Sense::click());

                            if resp.clicked() {
                                newly_selected = Some(chat);
                            }
                            ui.add_space(5.0);
                        }
                    });

                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Archive: {} msgs · {} deleted saved · {} edited",
                            self.stats_total, self.stats_deleted, self.stats_edited
                        ))
                        .size(11.0)
                        .color(Color32::from_rgb(145, 158, 182)),
                    );
                });
            });

        if let Some(chat) = newly_selected {
            self.select_chat(chat);
        }
    }

    fn render_main_chat(&mut self, ui: &mut egui::Ui) {
        let accent = self.config.accent.color();
        let outgoing_bg = self.config.accent.bubble_outgoing();

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::from_rgb(13, 16, 23))
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                // Optional error banner
                if let Some(err) = self.error_banner.clone() {
                    Frame::new()
                        .fill(Color32::from_rgb(115, 28, 42))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Error: {err}"))
                                        .color(Color32::WHITE)
                                        .strong(),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Dismiss").clicked() {
                                        self.error_banner = None;
                                    }
                                });
                            });
                        });
                }

                let Some(active_chat) = self.selected_chat() else {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.heading("Select a chat to view messages");
                            ui.label(
                                RichText::new("All received, edited, and deleted messages are archived locally in redb.")
                                    .color(Color32::from_rgb(145, 156, 178)),
                            );
                        });
                    });
                    return;
                };

                // Chat header bar
                egui::Panel::top("chat_header")
                    .frame(
                        Frame::new()
                            .fill(Color32::from_rgb(19, 23, 33))
                            .inner_margin(Margin::symmetric(14, 9))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(35, 41, 56))),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&active_chat.title)
                                            .size(15.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                    if let Some(uname) = &active_chat.username {
                                        ui.label(
                                            RichText::new(format!("@{uname}"))
                                                .size(12.0)
                                                .color(accent),
                                        );
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "Peer ID: {} · {} saved deleted · {} edited",
                                        active_chat.peer_id,
                                        active_chat.deleted_count,
                                        active_chat.edited_count
                                    ))
                                    .size(11.0)
                                    .color(Color32::from_rgb(140, 152, 175)),
                                );
                            });

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new("Export JSON")
                                            .fill(Color32::from_rgb(34, 41, 56))
                                            .corner_radius(CornerRadius::same(7)),
                                    )
                                    .on_hover_text("Export full chat archive including deleted & edited history")
                                    .clicked()
                                {
                                    self.export_active_chat();
                                }

                                if self.config.ghost.suppress_read_receipts() {
                                    if ui
                                        .add(
                                            egui::Button::new("Send Read Receipt")
                                                .fill(Color32::from_rgb(34, 48, 72))
                                                .corner_radius(CornerRadius::same(7)),
                                        )
                                        .on_hover_text("Explicitly mark this chat as read even while Ghost Mode is ON")
                                        .clicked()
                                    {
                                        if matches!(self.auth_stage, AuthStage::Authorized { .. }) {
                                            let _ = self.cmd_tx.send(BackendCommand::MarkAsRead {
                                                chat: active_chat.clone(),
                                            });
                                        } else {
                                            let _ = self.store.clear_unread(active_chat.peer_id);
                                            self.refresh_local_state();
                                            self.status_line = format!(
                                                "Marked '{}' read locally.",
                                                active_chat.title
                                            );
                                        }
                                    }
                                }

                                if toggle_pill(
                                    ui,
                                    "Deleted Only",
                                    self.show_deleted_only,
                                    Color32::from_rgb(148, 36, 56),
                                    "Show only Anti-Delete preserved messages in this chat",
                                ) {
                                    self.show_deleted_only = !self.show_deleted_only;
                                }

                                ui.add(
                                    TextEdit::singleline(&mut self.message_search)
                                        .hint_text("Filter messages...")
                                        .desired_width(150.0),
                                );
                            });
                        });

                        // Interactive Demo Simulator strip when in DemoMode
                        if self.auth_stage == AuthStage::DemoMode {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Sandbox Simulator:")
                                        .size(11.5)
                                        .strong()
                                        .color(Color32::from_rgb(165, 178, 205)),
                                );
                                if ui.small_button("+ Simulate Incoming").clicked() {
                                    self.demo_simulate_incoming();
                                }
                                if ui.small_button("Edit Last Message").clicked() {
                                    self.demo_simulate_edit_last();
                                }
                                if ui.small_button("Delete Last Message (Test Anti-Delete)").clicked() {
                                    self.demo_simulate_delete_last();
                                }
                            });
                        }
                    });

                // Bottom composer & status bar
                egui::Panel::bottom("composer_bar")
                    .frame(
                        Frame::new()
                            .fill(Color32::from_rgb(19, 23, 33))
                            .inner_margin(Margin::symmetric(14, 10))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(35, 41, 56))),
                    )
                    .show(ui, |ui| {
                        if let Some((reply_id, snippet)) = self.reply_to_msg.clone() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Replying to #{reply_id}: {snippet}"))
                                        .size(11.5)
                                        .color(accent),
                                );
                                if ui.small_button("Cancel").clicked() {
                                    self.reply_to_msg = None;
                                }
                            });
                            ui.add_space(4.0);
                        }

                        ui.horizontal(|ui| {
                            let input_w = (ui.available_width() - 96.0).max(160.0);
                            let resp = ui.add(
                                TextEdit::singleline(&mut self.composer_text)
                                    .hint_text(if self.config.ghost.suppress_typing() {
                                        "Write a message (Ghost Mode: typing indicator blocked)..."
                                    } else {
                                        "Write a message..."
                                    })
                                    .desired_width(input_w),
                            );
                            let enter_pressed = resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));

                            if ui
                                .add_sized(
                                    [84.0, 28.0],
                                    egui::Button::new(
                                        RichText::new("Send").strong().color(Color32::WHITE),
                                    )
                                    .fill(accent)
                                    .corner_radius(CornerRadius::same(8)),
                                )
                                .clicked()
                                || enter_pressed
                            {
                                self.send_current_message();
                            }
                        });

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&self.status_line)
                                .size(11.0)
                                .color(Color32::from_rgb(132, 144, 168)),
                        );
                    });

                // Scrollable messages area
                let msgs: Vec<StoredMessage> = self
                    .messages_by_chat
                    .get(&active_chat.peer_id)
                    .cloned()
                    .unwrap_or_default();

                let msg_filter = self.message_search.trim().to_lowercase();
                let visible_msgs: Vec<StoredMessage> = msgs
                    .into_iter()
                    .filter(|m| {
                        let deleted_ok = !self.show_deleted_only || m.is_deleted;
                        let query_ok = msg_filter.is_empty()
                            || m.text.to_lowercase().contains(&msg_filter)
                            || m.sender_name.to_lowercase().contains(&msg_filter)
                            || m.edit_history
                                .iter()
                                .any(|r| r.previous_text.to_lowercase().contains(&msg_filter));
                        deleted_ok && query_ok
                    })
                    .collect();

                egui::CentralPanel::default()
                    .frame(
                        Frame::new()
                            .fill(Color32::from_rgb(13, 16, 23))
                            .inner_margin(Margin::symmetric(16, 12)),
                    )
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt(("messages_scroll", active_chat.peer_id))
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if visible_msgs.is_empty() {
                                    ui.add_space(40.0);
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("No messages match the current filter.")
                                                .color(Color32::from_rgb(130, 140, 160)),
                                        );
                                    });
                                    return;
                                }

                                let max_bubble_w = (ui.available_width() * 0.72).clamp(280.0, 680.0);

                                for msg in &visible_msgs {
                                    let align = if msg.is_outgoing {
                                        Align::Max
                                    } else {
                                        Align::Min
                                    };
                                    let bubble_fill = if msg.is_deleted {
                                        Color32::from_rgb(56, 22, 32)
                                    } else if msg.is_outgoing {
                                        outgoing_bg
                                    } else {
                                        Color32::from_rgb(26, 31, 45)
                                    };
                                    let bubble_stroke = if msg.is_deleted {
                                        Stroke::new(1.2, Color32::from_rgb(220, 62, 88))
                                    } else if !msg.edit_history.is_empty() {
                                        Stroke::new(1.0, Color32::from_rgb(214, 148, 42))
                                    } else {
                                        Stroke::new(1.0, Color32::from_rgb(42, 50, 68))
                                    };

                                    ui.with_layout(Layout::top_down(align), |ui| {
                                        Frame::new()
                                            .fill(bubble_fill)
                                            .stroke(bubble_stroke)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::symmetric(12, 9))
                                            .show(ui, |ui| {
                                                ui.set_max_width(max_bubble_w);

                                                // Header row: sender + badges + timestamp
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new(&msg.sender_name)
                                                            .strong()
                                                            .size(12.0)
                                                            .color(if msg.is_outgoing {
                                                                Color32::from_rgb(208, 198, 255)
                                                            } else {
                                                                accent
                                                            }),
                                                    );
                                                    ui.label(
                                                        RichText::new(format_time_short(
                                                            msg.timestamp,
                                                        ))
                                                        .size(10.5)
                                                        .color(Color32::from_rgb(150, 160, 182)),
                                                    );

                                                    if msg.is_deleted
                                                        && self.config.ghost.show_deleted_mark
                                                    {
                                                        let del_when = msg
                                                            .deleted_at
                                                            .map(format_time_short)
                                                            .unwrap_or_default();
                                                        pill_tag(
                                                            ui,
                                                            &format!("DELETED {del_when}"),
                                                            Color32::from_rgb(190, 38, 62),
                                                            Color32::WHITE,
                                                        );
                                                    }

                                                    if !msg.edit_history.is_empty()
                                                        && self.config.ghost.show_edit_history_badges
                                                    {
                                                        let key = (msg.chat_id, msg.msg_id);
                                                        let expanded =
                                                            self.expanded_edit_history.contains(&key);
                                                        let label = format!(
                                                            "EDITED ({} prev) {}",
                                                            msg.edit_history.len(),
                                                            if expanded { "▼" } else { "▶" }
                                                        );
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(label)
                                                                        .size(10.5)
                                                                        .strong()
                                                                        .color(Color32::WHITE),
                                                                )
                                                                .fill(Color32::from_rgb(
                                                                    172, 108, 24,
                                                                ))
                                                                .corner_radius(CornerRadius::same(
                                                                    8,
                                                                )),
                                                            )
                                                            .clicked()
                                                        {
                                                            if expanded {
                                                                self.expanded_edit_history
                                                                    .remove(&key);
                                                            } else {
                                                                self.expanded_edit_history
                                                                    .insert(key);
                                                            }
                                                        }
                                                    }
                                                });

                                                // Reply quote indicator
                                                if let Some(reply_id) = msg.reply_to_msg_id {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "↳ Replying to message #{reply_id}"
                                                        ))
                                                        .size(11.0)
                                                        .italics()
                                                        .color(Color32::from_rgb(160, 172, 198)),
                                                    );
                                                }

                                                // Media badge
                                                if let Some(media) = &msg.media_badge {
                                                    ui.label(
                                                        RichText::new(media)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(Color32::from_rgb(125, 211, 252)),
                                                    );
                                                }

                                                // Message body
                                                if !msg.text.is_empty() {
                                                    ui.add_space(2.0);
                                                    ui.label(
                                                        RichText::new(&msg.text)
                                                            .size(13.5)
                                                            .color(Color32::from_rgb(238, 242, 250)),
                                                    );
                                                }

                                                // Expanded edit history timeline
                                                let key = (msg.chat_id, msg.msg_id);
                                                if !msg.edit_history.is_empty()
                                                    && self.expanded_edit_history.contains(&key)
                                                {
                                                    ui.add_space(6.0);
                                                    Frame::new()
                                                        .fill(Color32::from_rgb(34, 28, 18))
                                                        .stroke(Stroke::new(
                                                            1.0,
                                                            Color32::from_rgb(138, 92, 26),
                                                        ))
                                                        .corner_radius(CornerRadius::same(8))
                                                        .inner_margin(Margin::symmetric(8, 6))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(
                                                                    "Archived Edit History:",
                                                                )
                                                                .size(11.0)
                                                                .strong()
                                                                .color(Color32::from_rgb(
                                                                    251, 191, 36,
                                                                )),
                                                            );
                                                            for (idx, rev) in
                                                                msg.edit_history.iter().enumerate()
                                                            {
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "v{} [{}]: {}",
                                                                        idx + 1,
                                                                        format_time_full(
                                                                            rev.edited_at
                                                                        ),
                                                                        rev.previous_text
                                                                    ))
                                                                    .size(11.5)
                                                                    .color(Color32::from_rgb(
                                                                        235, 224, 196,
                                                                    )),
                                                                );
                                                            }
                                                        });
                                                }

                                                // Micro actions
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("Reply")
                                                                    .size(10.5)
                                                                    .color(Color32::from_rgb(
                                                                        172, 184, 206,
                                                                    )),
                                                            )
                                                            .frame(false),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.reply_to_msg = Some((
                                                            msg.msg_id,
                                                            truncate_str(&msg.text, 48),
                                                        ));
                                                    }
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("Copy")
                                                                    .size(10.5)
                                                                    .color(Color32::from_rgb(
                                                                        172, 184, 206,
                                                                    )),
                                                            )
                                                            .frame(false),
                                                        )
                                                        .clicked()
                                                    {
                                                        ui.ctx().copy_text(msg.text.clone());
                                                        self.status_line =
                                                            "Copied message text to clipboard."
                                                                .into();
                                                    }
                                                    ui.label(
                                                        RichText::new(format!("#{}", msg.msg_id))
                                                            .size(10.0)
                                                            .color(Color32::from_rgb(95, 108, 130)),
                                                    );
                                                });
                                            });
                                    });
                                    ui.add_space(8.0);
                                }
                            });
                    });
            });
    }

    fn render_auth_modal(&mut self, ui: &mut egui::Ui) {
        if !self.show_auth_modal {
            return;
        }
        let accent = self.config.accent.color();
        let mut open = self.show_auth_modal;

        egui::Window::new("Telegram MTProto Connection")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.label(
                    RichText::new("Connect directly to Telegram over pure-Rust MTProto (grammers)")
                        .size(12.5)
                        .color(Color32::from_rgb(175, 186, 208)),
                );
                ui.add_space(8.0);

                match self.auth_stage.clone() {
                    AuthStage::Authorized {
                        user_name,
                        username,
                        user_id,
                    } => {
                        ui.label(
                            RichText::new(format!(
                                "Signed in as {user_name} ({}) [ID: {user_id}]",
                                username
                                    .map(|u| format!("@{u}"))
                                    .unwrap_or_else(|| "no username".into())
                            ))
                            .strong()
                            .color(Color32::from_rgb(52, 211, 153)),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Refresh Dialogs").clicked() {
                                let _ = self.cmd_tx.send(BackendCommand::LoadDialogs);
                            }
                            if ui.button("Disconnect").clicked() {
                                let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Sign Out").color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(165, 36, 56)),
                                )
                                .clicked()
                            {
                                let _ = self.cmd_tx.send(BackendCommand::SignOut);
                                self.has_saved_session = false;
                            }
                        });
                    }

                    AuthStage::Connecting(msg) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(msg);
                        });
                        ui.add_space(8.0);
                        if ui.button("Cancel").clicked() {
                            let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                        }
                    }

                    AuthStage::AwaitingCode { phone } => {
                        ui.label(format!(
                            "Enter the Telegram verification code sent to {phone}:"
                        ));
                        ui.add_space(6.0);
                        ui.add(
                            TextEdit::singleline(&mut self.code_input)
                                .hint_text("12345")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Verify Code").color(Color32::WHITE),
                                    )
                                    .fill(accent),
                                )
                                .clicked()
                            {
                                let code = std::mem::take(&mut self.code_input);
                                let _ = self.cmd_tx.send(BackendCommand::SubmitCode { code });
                            }
                            if ui.button("Cancel").clicked() {
                                let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                            }
                        });
                    }

                    AuthStage::AwaitingPassword { hint } => {
                        ui.label("Two-Factor Authentication (2FA) password required.");
                        if !hint.is_empty() {
                            ui.label(
                                RichText::new(format!("Password hint: {hint}"))
                                    .color(Color32::from_rgb(251, 191, 36)),
                            );
                        }
                        ui.add_space(6.0);
                        ui.add(
                            TextEdit::singleline(&mut self.password_input)
                                .password(true)
                                .hint_text("Cloud password")
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Submit 2FA Password").color(Color32::WHITE),
                                    )
                                    .fill(accent),
                                )
                                .clicked()
                            {
                                let password = std::mem::take(&mut self.password_input);
                                let _ =
                                    self.cmd_tx.send(BackendCommand::SubmitPassword { password });
                            }
                            if ui.button("Cancel").clicked() {
                                let _ = self.cmd_tx.send(BackendCommand::Disconnect);
                            }
                        });
                    }

                    AuthStage::Disconnected | AuthStage::DemoMode => {
                        ui.label(
                            RichText::new(
                                "Get your personal API ID and API Hash at https://my.telegram.org (API development tools).",
                            )
                            .size(11.5)
                            .color(Color32::from_rgb(148, 163, 184)),
                        );
                        ui.add_space(8.0);

                        egui::Grid::new("auth_grid")
                            .num_columns(2)
                            .spacing([10.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("API ID:");
                                ui.add(
                                    TextEdit::singleline(&mut self.config.api_id)
                                        .hint_text("e.g. 12345678")
                                        .desired_width(280.0),
                                );
                                ui.end_row();

                                ui.label("API Hash:");
                                ui.add(
                                    TextEdit::singleline(&mut self.config.api_hash)
                                        .password(true)
                                        .hint_text("32-char hex string")
                                        .desired_width(280.0),
                                );
                                ui.end_row();

                                ui.label("Phone:");
                                ui.add(
                                    TextEdit::singleline(&mut self.config.phone)
                                        .hint_text("+12345678900")
                                        .desired_width(280.0),
                                );
                                ui.end_row();
                            });

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Connect & Send Code")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(accent),
                                )
                                .clicked()
                            {
                                self.error_banner = None;
                                match self.config.api_id.trim().parse::<i32>() {
                                    Ok(api_id) if !self.config.api_hash.trim().is_empty() => {
                                        let _ = self.store.save_config(&self.config);
                                        let _ = self.cmd_tx.send(BackendCommand::Connect {
                                            api_id,
                                            api_hash: self.config.api_hash.clone(),
                                            phone: self.config.phone.clone(),
                                        });
                                    }
                                    _ => {
                                        self.error_banner = Some(
                                            "Enter a valid numeric API ID and non-empty API Hash from my.telegram.org.".into(),
                                        );
                                    }
                                }
                            }

                            if self.auth_stage != AuthStage::DemoMode {
                                if ui.button("Open Local Sandbox").clicked() {
                                    if let Ok(chats) = seed_demo_sandbox(&self.store) {
                                        self.chats = chats;
                                        self.selected_chat_id =
                                            self.chats.first().map(|c| c.peer_id);
                                        self.refresh_local_state();
                                    }
                                    self.auth_stage = AuthStage::DemoMode;
                                    self.show_auth_modal = false;
                                }
                            }
                        });
                    }
                }
            });

        self.show_auth_modal = open;
    }

    fn render_settings_modal(&mut self, ui: &mut egui::Ui) {
        if !self.show_settings_modal {
            return;
        }
        let mut open = self.show_settings_modal;
        let mut changed = false;

        egui::Window::new("AyuGram RS Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.heading("Ghost Mode & Privacy");
                ui.add_space(4.0);
                changed |= ui
                    .checkbox(&mut self.config.ghost.ghost_mode, "Enable Ghost Mode (Master)")
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.dont_read_messages,
                        "Don't send read receipts when opening chats",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.dont_send_typing,
                        "Never broadcast typing / upload actions",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.stay_offline,
                        "Keep account presence forced offline",
                    )
                    .changed();

                ui.add_space(8.0);
                ui.separator();
                ui.heading("Anti-Delete & Edit History");
                ui.add_space(4.0);
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.save_deleted_messages,
                        "Save deleted messages locally (Anti-Delete)",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.save_edit_history,
                        "Record all previous versions of edited messages",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.show_deleted_mark,
                        "Show [DELETED] badge on archived deletions",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.ghost.show_edit_history_badges,
                        "Show expandable Edit History button on edited messages",
                    )
                    .changed();

                ui.add_space(8.0);
                ui.separator();
                ui.heading("Accent Theme");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for theme in AccentTheme::all() {
                        let active = self.config.accent == theme;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(theme.label()).color(Color32::WHITE),
                                )
                                .fill(if active {
                                    theme.color()
                                } else {
                                    Color32::from_rgb(38, 44, 58)
                                })
                                .corner_radius(CornerRadius::same(8)),
                            )
                            .clicked()
                        {
                            self.config.accent = theme;
                            changed = true;
                        }
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.label(
                    RichText::new(format!("Local Archive DB: {}", self.data_dir.display()))
                        .size(11.0)
                        .color(Color32::from_rgb(138, 150, 174)),
                );
            });

        self.show_settings_modal = open;
        if changed {
            self.save_config_and_sync_ghost(ui.ctx());
        }
    }
}

impl eframe::App for AyuGramApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_backend_events();
        self.render_top_bar(ui);
        self.render_sidebar(ui);
        self.render_main_chat(ui);
        self.render_auth_modal(ui);
        self.render_settings_modal(ui);
    }
}

fn apply_dark_theme(ctx: &egui::Context, accent: AccentTheme) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(20, 24, 34);
    visuals.panel_fill = Color32::from_rgb(15, 18, 26);
    visuals.extreme_bg_color = Color32::from_rgb(11, 13, 20);
    visuals.selection.bg_fill = accent.color();
    visuals.hyperlink_color = accent.color();
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 36, 50);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 50, 68);
    visuals.widgets.active.bg_fill = accent.color();
    ctx.set_visuals(visuals);
}

fn toggle_pill(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    active_bg: Color32,
    tooltip: &str,
) -> bool {
    let fill = if active {
        active_bg
    } else {
        Color32::from_rgb(32, 37, 50)
    };
    let text_color = if active {
        Color32::WHITE
    } else {
        Color32::from_rgb(142, 154, 176)
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(text_color))
            .fill(fill)
            .corner_radius(CornerRadius::same(12)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

fn pill_tag(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).strong().color(fg));
        });
}

fn avatar_color_for(peer_id: i64) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(124, 58, 237),
        Color32::from_rgb(37, 99, 235),
        Color32::from_rgb(5, 150, 105),
        Color32::from_rgb(217, 119, 6),
        Color32::from_rgb(225, 29, 72),
        Color32::from_rgb(8, 145, 178),
    ];
    let idx = (peer_id.unsigned_abs() as usize) % PALETTE.len();
    PALETTE[idx]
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
