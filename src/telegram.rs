use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use grammers_client::Client;
use grammers_client::client::{LoginToken, PasswordToken, SignInError};
use grammers_client::media::Media;
use grammers_client::message::{InputMessage, Message};
use grammers_client::peer::{Dialog, Peer};
use grammers_client::update::Update;
use grammers_mtsender::{InvocationError, SenderPool, UpdatesConfiguration};
use grammers_session::Session;
use grammers_session::types::{
    ChannelKind, PeerAuth, PeerId, PeerInfo, PeerRef, UpdateState, UpdatesState,
};
use grammers_session::updates::UpdatesLike;
use grammers_tl_types as tl;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::models::{
    AuthStage, ChatKind, ChatSummary, ContactEntry, GhostSettings, StoredMessage,
};
use crate::session::FileSession;
use crate::storage::ArchiveStore;

#[derive(Debug)]
pub enum BackendCommand {
    StartQrLogin {
        api_id: i32,
        api_hash: String,
    },
    Connect {
        api_id: i32,
        api_hash: String,
        phone: String,
    },
    SubmitCode {
        code: String,
    },
    SubmitPassword {
        password: String,
    },
    LoadDialogs,
    LoadContacts,
    LoadMessages {
        chat: ChatSummary,
    },
    SendMessage {
        chat: ChatSummary,
        text: String,
        reply_to: Option<i32>,
    },
    SetArchived {
        chat: ChatSummary,
        archived: bool,
    },
    MarkAsRead {
        chat: ChatSummary,
    },
    MarkAllRead,
    UpdateGhostSettings(GhostSettings),
    SignOut,
    Disconnect,
}

#[derive(Debug, Clone)]
pub enum BackendEvent {
    AuthChanged(AuthStage),
    Status(String),
    Error(String),
    DialogsUpdated(Vec<ChatSummary>),
    ContactsUpdated(Vec<ContactEntry>),
    MessagesUpdated {
        chat_id: i64,
        messages: Vec<StoredMessage>,
    },
    ArchiveStats {
        total: usize,
        deleted: usize,
        edited: usize,
    },
}

enum InternalEvent {
    QrAuthorized {
        conn_id: u64,
    },
    QrPasswordRequired {
        conn_id: u64,
        token: PasswordToken,
    },
}

struct ActiveConnection {
    conn_id: u64,
    client: Client,
    session: Arc<FileSession>,
    runner_task: JoinHandle<()>,
    updates_task: Option<JoinHandle<()>>,
    qr_task: Option<JoinHandle<()>>,
    updates_rx: Option<mpsc::Receiver<UpdatesLike>>,
    login_token: Option<LoginToken>,
    password_token: Option<PasswordToken>,
}

impl ActiveConnection {
    fn abort_qr(&mut self) {
        if let Some(t) = self.qr_task.take() {
            t.abort();
        }
    }

    fn shutdown(mut self) {
        self.abort_qr();
        if let Some(t) = self.updates_task.take() {
            t.abort();
        }
        self.client.disconnect();
        self.runner_task.abort();
    }
}

pub fn spawn_telegram_backend(
    runtime: &tokio::runtime::Runtime,
    store: ArchiveStore,
    session_path: PathBuf,
    initial_ghost: GhostSettings,
    repaint_ctx: egui::Context,
) -> (
    mpsc::UnboundedSender<BackendCommand>,
    mpsc::UnboundedReceiver<BackendEvent>,
) {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<BackendEvent>();
    let (int_tx, mut int_rx) = mpsc::unbounded_channel::<InternalEvent>();
    let ghost_state = Arc::new(RwLock::new(initial_ghost));

    let emit = {
        let evt_tx = evt_tx.clone();
        let repaint_ctx = repaint_ctx.clone();
        move |event: BackendEvent| {
            let _ = evt_tx.send(event);
            repaint_ctx.request_repaint();
        }
    };

    runtime.spawn(async move {
        let mut active: Option<ActiveConnection> = None;
        let mut conn_gen: u64 = 0;

        loop {
            tokio::select! {
                maybe_int = int_rx.recv() => {
                    let Some(internal) = maybe_int else {
                        continue;
                    };
                    match internal {
                        InternalEvent::QrAuthorized { conn_id } => {
                            if let Some(conn) = active.as_mut() {
                                if conn.conn_id == conn_id {
                                    conn.abort_qr();
                                    finish_authorization(
                                        conn,
                                        &store,
                                        &ghost_state,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                            }
                        }
                        InternalEvent::QrPasswordRequired { conn_id, token } => {
                            if let Some(conn) = active.as_mut() {
                                if conn.conn_id == conn_id {
                                    conn.abort_qr();
                                    let hint = token.hint().unwrap_or("").to_string();
                                    conn.password_token = Some(token);
                                    emit(BackendEvent::AuthChanged(AuthStage::AwaitingPassword { hint }));
                                    emit(BackendEvent::Status(
                                        "QR scanned! Enter your 2FA Cloud Password to complete sign-in.".into(),
                                    ));
                                }
                            }
                        }
                    }
                }

                maybe_cmd = cmd_rx.recv() => {
                    let Some(cmd) = maybe_cmd else {
                        break;
                    };
                    match cmd {
                        BackendCommand::UpdateGhostSettings(new_ghost) => {
                            if let Ok(mut guard) = ghost_state.write() {
                                *guard = new_ghost.clone();
                            }
                            if new_ghost.enforce_offline() {
                                if let Some(conn) = active.as_ref() {
                                    let _ = enforce_offline(&conn.client).await;
                                }
                            }
                        }

                        BackendCommand::Disconnect => {
                            if let Some(conn) = active.take() {
                                conn.shutdown();
                            }
                            emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                            emit(BackendEvent::Status("Disconnected from Telegram.".into()));
                        }

                        BackendCommand::SignOut => {
                            if let Some(conn) = active.take() {
                                let _ = conn.client.sign_out().await;
                                let _ = conn.session.clear();
                                conn.shutdown();
                            } else {
                                let sess = FileSession::load_or_create(&session_path);
                                let _ = sess.clear();
                            }
                            emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                            emit(BackendEvent::Status(
                                "Signed out and cleared local MTProto session.".into(),
                            ));
                        }

                        BackendCommand::StartQrLogin { api_id, api_hash } => {
                            if let Some(prev) = active.take() {
                                prev.shutdown();
                            }
                            conn_gen = conn_gen.wrapping_add(1);
                            let this_gen = conn_gen;

                            emit(BackendEvent::AuthChanged(AuthStage::Connecting(
                                "Generating Telegram QR login code...".into(),
                            )));

                            let session = Arc::new(FileSession::load_or_create(&session_path));
                            let pool = SenderPool::new(Arc::clone(&session), api_id);
                            let client = Client::new(pool.handle);
                            let updates_rx = pool.updates;
                            let runner_task = tokio::spawn(pool.runner.run());

                            match client.is_authorized().await {
                                Ok(true) => {
                                    let mut conn = ActiveConnection {
                                        conn_id: this_gen,
                                        client,
                                        session,
                                        runner_task,
                                        updates_task: None,
                                        qr_task: None,
                                        updates_rx: Some(updates_rx),
                                        login_token: None,
                                        password_token: None,
                                    };
                                    finish_authorization(
                                        &mut conn,
                                        &store,
                                        &ghost_state,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    active = Some(conn);
                                }
                                Ok(false) => {
                                    let qr_client = client.clone();
                                    let qr_session = Arc::clone(&session);
                                    let qr_evt_tx = evt_tx.clone();
                                    let qr_int_tx = int_tx.clone();
                                    let qr_repaint = repaint_ctx.clone();
                                    let api_hash_owned = api_hash.trim().to_string();

                                    let qr_task = tokio::spawn(async move {
                                        run_qr_login_loop(
                                            this_gen,
                                            api_id,
                                            api_hash_owned,
                                            qr_client,
                                            qr_session,
                                            qr_evt_tx,
                                            qr_int_tx,
                                            qr_repaint,
                                        )
                                        .await;
                                    });

                                    active = Some(ActiveConnection {
                                        conn_id: this_gen,
                                        client,
                                        session,
                                        runner_task,
                                        updates_task: None,
                                        qr_task: Some(qr_task),
                                        updates_rx: Some(updates_rx),
                                        login_token: None,
                                        password_token: None,
                                    });
                                }
                                Err(err) => {
                                    runner_task.abort();
                                    emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                    emit(BackendEvent::Error(format_api_error("Telegram connection failed", &err)));
                                }
                            }
                        }

                        BackendCommand::Connect {
                            api_id,
                            api_hash,
                            phone,
                        } => {
                            if let Some(prev) = active.take() {
                                prev.shutdown();
                            }
                            conn_gen = conn_gen.wrapping_add(1);
                            let this_gen = conn_gen;

                            emit(BackendEvent::AuthChanged(AuthStage::Connecting(
                                "Connecting to Telegram MTProto datacenters...".into(),
                            )));

                            let session = Arc::new(FileSession::load_or_create(&session_path));
                            let pool = SenderPool::new(Arc::clone(&session), api_id);
                            let client = Client::new(pool.handle);
                            let updates_rx = pool.updates;
                            let runner_task = tokio::spawn(pool.runner.run());

                            match client.is_authorized().await {
                                Ok(true) => {
                                    let mut conn = ActiveConnection {
                                        conn_id: this_gen,
                                        client: client.clone(),
                                        session,
                                        runner_task,
                                        updates_task: None,
                                        qr_task: None,
                                        updates_rx: Some(updates_rx),
                                        login_token: None,
                                        password_token: None,
                                    };
                                    finish_authorization(
                                        &mut conn,
                                        &store,
                                        &ghost_state,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    active = Some(conn);
                                }
                                Ok(false) => {
                                    if phone.trim().is_empty() {
                                        runner_task.abort();
                                        emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                        emit(BackendEvent::Error(
                                            "Enter your phone number (with country code, e.g. +7...) to request a login code.".into(),
                                        ));
                                        continue;
                                    }
                                    emit(BackendEvent::Status(format!(
                                        "Requesting Telegram login code for {}...",
                                        phone.trim()
                                    )));
                                    match client
                                        .request_login_code(phone.trim(), api_hash.trim())
                                        .await
                                    {
                                        Ok(token) => {
                                            active = Some(ActiveConnection {
                                                conn_id: this_gen,
                                                client,
                                                session,
                                                runner_task,
                                                updates_task: None,
                                                qr_task: None,
                                                updates_rx: Some(updates_rx),
                                                login_token: Some(token),
                                                password_token: None,
                                            });
                                            emit(BackendEvent::AuthChanged(AuthStage::AwaitingCode {
                                                phone: phone.trim().to_string(),
                                            }));
                                            emit(BackendEvent::Status(
                                                "Login code sent! Check your Telegram app or SMS.".into(),
                                            ));
                                        }
                                        Err(err) => {
                                            runner_task.abort();
                                            emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                            emit(BackendEvent::Error(format_api_error(
                                                "Failed to send login code",
                                                &err,
                                            )));
                                        }
                                    }
                                }
                                Err(err) => {
                                    runner_task.abort();
                                    emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                    emit(BackendEvent::Error(format_api_error(
                                        "Telegram connection failed",
                                        &err,
                                    )));
                                }
                            }
                        }

                        BackendCommand::SubmitCode { code } => {
                            let Some(conn) = active.as_mut() else {
                                emit(BackendEvent::Error("Not connected to Telegram.".into()));
                                continue;
                            };
                            let Some(token) = conn.login_token.as_ref() else {
                                emit(BackendEvent::Error(
                                    "No pending login code request. Click Next again.".into(),
                                ));
                                continue;
                            };

                            emit(BackendEvent::Status("Verifying login code...".into()));
                            match conn.client.sign_in(token, code.trim()).await {
                                Ok(_user) => {
                                    conn.login_token = None;
                                    finish_authorization(
                                        conn,
                                        &store,
                                        &ghost_state,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                                Err(SignInError::PasswordRequired(pw_token)) => {
                                    let hint = pw_token.hint().unwrap_or("").to_string();
                                    conn.password_token = Some(pw_token);
                                    emit(BackendEvent::AuthChanged(AuthStage::AwaitingPassword {
                                        hint,
                                    }));
                                    emit(BackendEvent::Status(
                                        "Two-factor authentication password required.".into(),
                                    ));
                                }
                                Err(SignInError::InvalidCode) => {
                                    emit(BackendEvent::Error(
                                        "Invalid login code. Please check and try again.".into(),
                                    ));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Sign-in failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::SubmitPassword { password } => {
                            let Some(conn) = active.as_mut() else {
                                emit(BackendEvent::Error("Not connected to Telegram.".into()));
                                continue;
                            };
                            let Some(pw_token) = conn.password_token.take() else {
                                emit(BackendEvent::Error("No pending 2FA challenge.".into()));
                                continue;
                            };

                            emit(BackendEvent::Status("Checking 2FA password...".into()));
                            match conn
                                .client
                                .check_password(pw_token, password.as_bytes())
                                .await
                            {
                                Ok(_user) => {
                                    finish_authorization(
                                        conn,
                                        &store,
                                        &ghost_state,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                                Err(SignInError::InvalidPassword(retry_token)) => {
                                    conn.password_token = Some(retry_token);
                                    emit(BackendEvent::Error(
                                        "Incorrect 2FA password. Please try again.".into(),
                                    ));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("2FA check failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::LoadDialogs => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_dialogs(
                                &conn.client,
                                &conn.session,
                                &store,
                                &evt_tx,
                                &repaint_ctx,
                            )
                            .await;
                        }

                        BackendCommand::LoadContacts => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_contacts(&conn.client, &evt_tx, &repaint_ctx).await;
                        }

                        BackendCommand::LoadMessages { chat } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let ghost = ghost_state
                                .read()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            if let Some(peer_ref) = peer_ref_from_summary(&chat) {
                                let mut iter = conn.client.iter_messages(peer_ref).limit(60);
                                let mut fetched = 0usize;
                                while let Ok(Some(msg)) = iter.next().await {
                                    let stored = message_to_stored(&msg, chat.peer_id);
                                    let _ = store.upsert_message(stored, ghost.save_edit_history);
                                    fetched += 1;
                                }

                                // Fetch pinned message if present for the group/channel banner
                                if let Ok(Some(pinned)) = conn.client.get_pinned_message(peer_ref).await {
                                    let pinned_text = if !pinned.text().is_empty() {
                                        pinned.text().replace('\n', " ")
                                    } else {
                                        media_label(&pinned).unwrap_or_else(|| "Pinned message".into())
                                    };
                                    let _ = store.set_chat_pinned_message(chat.peer_id, Some(pinned_text));
                                }

                                if !ghost.suppress_read_receipts() {
                                    let _ = conn.client.mark_as_read(peer_ref).await;
                                    let _ = store.clear_unread(chat.peer_id);
                                }
                                if ghost.enforce_offline() {
                                    let _ = enforce_offline(&conn.client).await;
                                }
                                if let Ok(messages) = store.get_messages(chat.peer_id) {
                                    emit(BackendEvent::MessagesUpdated {
                                        chat_id: chat.peer_id,
                                        messages,
                                    });
                                }
                                if let Ok(chats) = store.list_chats() {
                                    emit(BackendEvent::DialogsUpdated(chats));
                                }
                                emit_stats(&store, &evt_tx, &repaint_ctx);
                                emit(BackendEvent::Status(format!(
                                    "Synced {fetched} messages for {}.",
                                    chat.title
                                )));
                            }
                        }

                        BackendCommand::SendMessage {
                            chat,
                            text,
                            reply_to,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let ghost = ghost_state
                                .read()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                emit(BackendEvent::Error("Invalid peer ID for chat.".into()));
                                continue;
                            };
                            let mut input = InputMessage::new().text(text);
                            if let Some(reply_id) = reply_to {
                                input = input.reply_to(Some(reply_id));
                            }
                            match conn.client.send_message(peer_ref, input).await {
                                Ok(sent) => {
                                    let stored = message_to_stored(&sent, chat.peer_id);
                                    let _ = store.upsert_message(stored, ghost.save_edit_history);
                                    if ghost.enforce_offline() {
                                        let _ = enforce_offline(&conn.client).await;
                                    }
                                    if let Ok(messages) = store.get_messages(chat.peer_id) {
                                        emit(BackendEvent::MessagesUpdated {
                                            chat_id: chat.peer_id,
                                            messages,
                                        });
                                    }
                                    if let Ok(chats) = store.list_chats() {
                                        emit(BackendEvent::DialogsUpdated(chats));
                                    }
                                    emit_stats(&store, &evt_tx, &repaint_ctx);
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to send message: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::SetArchived { chat, archived } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let folder_id = if archived { 1 } else { 0 };
                            if let Some(peer_ref) = peer_ref_from_summary(&chat) {
                                let req = tl::functions::folders::EditPeerFolders {
                                    folder_peers: vec![tl::enums::InputFolderPeer::Peer(
                                        tl::types::InputFolderPeer {
                                            peer: peer_ref.into(),
                                            folder_id,
                                        },
                                    )],
                                };
                                match conn.client.invoke(&req).await {
                                    Ok(_) => {
                                        let _ = store.set_chat_folder(chat.peer_id, folder_id);
                                        if let Ok(chats) = store.list_chats() {
                                            emit(BackendEvent::DialogsUpdated(chats));
                                        }
                                        emit(BackendEvent::Status(if archived {
                                            format!("Archived '{}'.", chat.title)
                                        } else {
                                            format!("Unarchived '{}'.", chat.title)
                                        }));
                                    }
                                    Err(err) => {
                                        emit(BackendEvent::Error(format!(
                                            "Failed to update archive folder: {err}"
                                        )));
                                    }
                                }
                            }
                        }

                        BackendCommand::MarkAsRead { chat } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            if let Some(peer_ref) = peer_ref_from_summary(&chat) {
                                match conn.client.mark_as_read(peer_ref).await {
                                    Ok(()) => {
                                        let _ = store.clear_unread(chat.peer_id);
                                        if let Ok(chats) = store.list_chats() {
                                            emit(BackendEvent::DialogsUpdated(chats));
                                        }
                                        emit(BackendEvent::Status(format!(
                                            "Marked '{}' as read on Telegram.",
                                            chat.title
                                        )));
                                    }
                                    Err(err) => {
                                        emit(BackendEvent::Error(format!(
                                            "Failed to mark chat read: {err}"
                                        )));
                                    }
                                }
                            }
                        }

                        BackendCommand::MarkAllRead => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            if let Ok(chats) = store.list_chats() {
                                let mut count = 0usize;
                                for chat in chats.into_iter().filter(|c| c.unread_count > 0) {
                                    if let Some(peer_ref) = peer_ref_from_summary(&chat) {
                                        if conn.client.mark_as_read(peer_ref).await.is_ok() {
                                            let _ = store.clear_unread(chat.peer_id);
                                            count += 1;
                                        }
                                    }
                                }
                                if let Ok(updated) = store.list_chats() {
                                    emit(BackendEvent::DialogsUpdated(updated));
                                }
                                emit(BackendEvent::Status(format!(
                                    "Marked {count} unread chat(s) as read on server."
                                )));
                            }
                        }
                    }
                }
            }
        }
    });

    (cmd_tx, evt_rx)
}

async fn run_qr_login_loop(
    conn_id: u64,
    api_id: i32,
    api_hash: String,
    client: Client,
    session: Arc<FileSession>,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    int_tx: mpsc::UnboundedSender<InternalEvent>,
    repaint_ctx: egui::Context,
) {
    let mut last_url = String::new();
    let mut consecutive_errors = 0u32;

    loop {
        let req = tl::functions::auth::ExportLoginToken {
            api_id,
            api_hash: api_hash.clone(),
            except_ids: Vec::new(),
        };

        match client.invoke(&req).await {
            Ok(tl::enums::auth::LoginToken::Token(t)) => {
                consecutive_errors = 0;
                let encoded = URL_SAFE_NO_PAD.encode(&t.token);
                let login_url = format!("tg://login?token={encoded}");
                if login_url != last_url {
                    last_url = login_url.clone();
                    let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::QrReady {
                        login_url,
                        expires: t.expires,
                    }));
                    repaint_ctx.request_repaint();
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            Ok(tl::enums::auth::LoginToken::MigrateTo(m)) => {
                let _ = session.set_home_dc_id(m.dc_id).await;
                let import_req = tl::functions::auth::ImportLoginToken { token: m.token };
                match client.invoke_in_dc(m.dc_id, &import_req).await {
                    Ok(tl::enums::auth::LoginToken::Success(s)) => {
                        complete_qr_session(&client, &session, s.authorization).await;
                        let _ = int_tx.send(InternalEvent::QrAuthorized { conn_id });
                        return;
                    }
                    Ok(tl::enums::auth::LoginToken::Token(t)) => {
                        let encoded = URL_SAFE_NO_PAD.encode(&t.token);
                        let login_url = format!("tg://login?token={encoded}");
                        last_url = login_url.clone();
                        let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::QrReady {
                            login_url,
                            expires: t.expires,
                        }));
                        repaint_ctx.request_repaint();
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Ok(tl::enums::auth::LoginToken::MigrateTo(_)) => {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                        fetch_and_send_2fa(&client, conn_id, &evt_tx, &int_tx, &repaint_ctx).await;
                        return;
                    }
                    Err(err) => {
                        let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::Disconnected));
                        let _ = evt_tx.send(BackendEvent::Error(format_api_error(
                            "QR migration failed",
                            &err,
                        )));
                        repaint_ctx.request_repaint();
                        return;
                    }
                }
            }
            Ok(tl::enums::auth::LoginToken::Success(s)) => {
                complete_qr_session(&client, &session, s.authorization).await;
                let _ = int_tx.send(InternalEvent::QrAuthorized { conn_id });
                return;
            }
            Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                fetch_and_send_2fa(&client, conn_id, &evt_tx, &int_tx, &repaint_ctx).await;
                return;
            }
            Err(err) => {
                consecutive_errors += 1;
                let is_fatal_api = err.is("API_ID_PUBLISHED_FLOOD")
                    || err.is("API_ID_INVALID")
                    || err.is("API_ID_DISABLED");
                if is_fatal_api || consecutive_errors >= 3 {
                    let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::Disconnected));
                    let _ = evt_tx.send(BackendEvent::Error(format_api_error(
                        "QR login failed",
                        &err,
                    )));
                    repaint_ctx.request_repaint();
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

async fn fetch_and_send_2fa(
    client: &Client,
    conn_id: u64,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    int_tx: &mpsc::UnboundedSender<InternalEvent>,
    repaint_ctx: &egui::Context,
) {
    match client.invoke(&tl::functions::account::GetPassword {}).await {
        Ok(pw_enum) => {
            let pw: tl::types::account::Password = pw_enum.into();
            let token = PasswordToken::new(pw);
            let _ = int_tx.send(InternalEvent::QrPasswordRequired { conn_id, token });
        }
        Err(err) => {
            let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::Disconnected));
            let _ = evt_tx.send(BackendEvent::Error(format!(
                "Failed to fetch 2FA parameters: {err}"
            )));
            repaint_ctx.request_repaint();
        }
    }
}

async fn complete_qr_session(
    client: &Client,
    session: &Arc<FileSession>,
    auth_enum: tl::enums::auth::Authorization,
) {
    if let tl::enums::auth::Authorization::Authorization(auth) = auth_enum {
        if let tl::enums::User::User(u) = auth.user {
            let _ = session
                .cache_peer(PeerInfo::User {
                    id: u.id,
                    auth: u.access_hash.map(PeerAuth::from_hash),
                    bot: Some(u.bot),
                    is_self: Some(true),
                })
                .await;
        }
    }
    if let Ok(tl::enums::updates::State::State(state)) =
        client.invoke(&tl::functions::updates::GetState {}).await
    {
        let _ = session
            .set_update_state(UpdateState::All(UpdatesState {
                pts: state.pts,
                qts: state.qts,
                date: state.date,
                seq: state.seq,
                channels: Vec::new(),
            }))
            .await;
    }
}

fn format_api_error(prefix: &str, err: &InvocationError) -> String {
    if err.is("API_ID_PUBLISHED_FLOOD")
        || err.is("API_ID_INVALID")
        || err.is("API_ID_DISABLED")
    {
        format!(
            "{prefix}: Telegram rate-limited the shared open-source API key ({err}). Open 'API Settings' below and paste your free API ID & Hash from my.telegram.org."
        )
    } else {
        format!("{prefix}: {err}")
    }
}

async fn finish_authorization(
    conn: &mut ActiveConnection,
    store: &ArchiveStore,
    ghost_state: &Arc<RwLock<GhostSettings>>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let dc_id = conn.session.home_dc_id().unwrap_or(2);
    let me_result = conn.client.get_me().await;
    let (user_name, username, phone, user_id) = match me_result {
        Ok(me) => {
            let name = me.full_name();
            let uname = me.username().map(ToString::to_string);
            let phone = match &me.raw {
                tl::enums::User::User(u) => u.phone.clone().map(|p| {
                    if p.starts_with('+') {
                        p
                    } else {
                        format!("+{p}")
                    }
                }),
                _ => None,
            };
            let uid = me.id().bot_api_dialog_id().unwrap_or(0);
            (
                if name.is_empty() {
                    "Telegram User".into()
                } else {
                    name
                },
                uname,
                phone,
                uid,
            )
        }
        Err(_) => ("Telegram User".into(), None, None, 0),
    };

    let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::Authorized {
        user_name: user_name.clone(),
        username,
        phone,
        user_id,
        dc_id,
    }));
    repaint_ctx.request_repaint();

    let ghost = ghost_state
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();
    if ghost.enforce_offline() {
        let _ = enforce_offline(&conn.client).await;
    }

    load_and_emit_dialogs(&conn.client, &conn.session, store, evt_tx, repaint_ctx).await;
    load_and_emit_contacts(&conn.client, evt_tx, repaint_ctx).await;

    if let Some(updates_rx) = conn.updates_rx.take() {
        let client = conn.client.clone();
        let store = store.clone();
        let ghost_state = Arc::clone(ghost_state);
        let evt_tx = evt_tx.clone();
        let repaint_ctx = repaint_ctx.clone();

        conn.updates_task = Some(tokio::spawn(async move {
            let config = UpdatesConfiguration {
                catch_up: true,
                ..Default::default()
            };
            let mut stream = match client.stream_updates(updates_rx, config).await {
                Ok(s) => s,
                Err(err) => {
                    let _ = evt_tx.send(BackendEvent::Error(format!(
                        "Live updates stream failed: {err}"
                    )));
                    repaint_ctx.request_repaint();
                    return;
                }
            };

            loop {
                match stream.next().await {
                    Ok(update) => {
                        handle_live_update(
                            &client,
                            update,
                            &store,
                            &ghost_state,
                            &evt_tx,
                            &repaint_ctx,
                        )
                        .await;
                    }
                    Err(err) => {
                        let _ = evt_tx.send(BackendEvent::Status(format!(
                            "Update stream reconnecting: {err}"
                        )));
                        repaint_ctx.request_repaint();
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        }));
    }

    let _ = evt_tx.send(BackendEvent::Status(format!(
        "Signed in as {user_name}. Ghost Mode & Anti-Delete active."
    )));
    repaint_ctx.request_repaint();
}

async fn handle_live_update(
    client: &Client,
    update: Update,
    store: &ArchiveStore,
    ghost_state: &Arc<RwLock<GhostSettings>>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let ghost = ghost_state
        .read()
        .map(|g| g.clone())
        .unwrap_or_default();

    match update {
        Update::NewMessage(msg) => {
            let chat_id = msg.peer_id().bot_api_dialog_id().unwrap_or(0);
            if chat_id == 0 {
                return;
            }
            let stored = message_to_stored(&msg, chat_id);
            let _ = store.upsert_message(stored, ghost.save_edit_history);

            if let Ok(messages) = store.get_messages(chat_id) {
                let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
            }
            if let Ok(chats) = store.list_chats() {
                let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
            }
            emit_stats(store, evt_tx, repaint_ctx);

            if ghost.enforce_offline() {
                let _ = enforce_offline(client).await;
            }
        }

        Update::MessageEdited(msg) => {
            let chat_id = msg.peer_id().bot_api_dialog_id().unwrap_or(0);
            if chat_id == 0 {
                return;
            }
            let stored = message_to_stored(&msg, chat_id);
            if let Ok((_, recorded_edit)) = store.upsert_message(stored, ghost.save_edit_history) {
                if recorded_edit {
                    let _ = evt_tx.send(BackendEvent::Status(format!(
                        "Captured edit revision for message #{} in chat {chat_id}.",
                        msg.id()
                    )));
                }
            }
            if let Ok(messages) = store.get_messages(chat_id) {
                let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
            }
            if let Ok(chats) = store.list_chats() {
                let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
            }
            emit_stats(store, evt_tx, repaint_ctx);
        }

        Update::MessageDeleted(deletion) => {
            let channel_peer_id = deletion
                .channel_id()
                .and_then(PeerId::channel)
                .and_then(PeerId::bot_api_dialog_id);
            let ids = deletion.messages();
            if let Ok(affected_chats) =
                store.mark_messages_deleted(channel_peer_id, ids, ghost.save_deleted_messages)
            {
                if !affected_chats.is_empty() && ghost.save_deleted_messages {
                    let _ = evt_tx.send(BackendEvent::Status(format!(
                        "Anti-Delete preserved {} deleted message(s) locally!",
                        ids.len()
                    )));
                }
                for chat_id in affected_chats {
                    if let Ok(messages) = store.get_messages(chat_id) {
                        let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
                    }
                }
                if let Ok(chats) = store.list_chats() {
                    let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
                }
                emit_stats(store, evt_tx, repaint_ctx);
            }
        }

        _ => {}
    }
}

async fn load_and_emit_dialogs(
    client: &Client,
    session: &Arc<FileSession>,
    store: &ArchiveStore,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    // 1. Main dialogs (folder_id = 0)
    let mut iter = client.iter_dialogs().limit(80);
    while let Ok(Some(dialog)) = iter.next().await {
        if matches!(dialog.raw, tl::enums::Dialog::Folder(_)) {
            continue;
        }
        if let Some(summary) = dialog_to_summary(&dialog) {
            let _ = store.upsert_chat(summary.clone());
            if let Some(last) = dialog.last_message.as_ref() {
                let stored = message_to_stored(last, summary.peer_id);
                let _ = store.upsert_message(stored, true);
            }
        }
    }

    // 2. Archived folder dialogs (folder_id = 1) — real archived groups, channels, & chats!
    load_archived_folder_dialogs(client, session, store).await;

    if let Ok(chats) = store.list_chats() {
        let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
    }
    emit_stats(store, evt_tx, repaint_ctx);
}

async fn load_archived_folder_dialogs(
    client: &Client,
    session: &Arc<FileSession>,
    store: &ArchiveStore,
) {
    let req = tl::functions::messages::GetDialogs {
        exclude_pinned: false,
        folder_id: Some(1),
        offset_date: 0,
        offset_id: 0,
        offset_peer: tl::enums::InputPeer::Empty,
        limit: 80,
        hash: 0,
    };
    let Ok(resp) = client.invoke(&req).await else {
        return;
    };

    let (dialogs, messages, users, chats) = match resp {
        tl::enums::messages::Dialogs::Dialogs(d) => (d.dialogs, d.messages, d.users, d.chats),
        tl::enums::messages::Dialogs::Slice(d) => (d.dialogs, d.messages, d.users, d.chats),
        tl::enums::messages::Dialogs::NotModified(_) => return,
    };

    let mut user_map: HashMap<i64, tl::types::User> = HashMap::new();
    let mut chat_map: HashMap<i64, tl::enums::Chat> = HashMap::new();
    let mut msg_map: HashMap<i32, tl::types::Message> = HashMap::new();
    let mut peer_infos: Vec<PeerInfo> = Vec::new();

    for u_enum in users {
        if let tl::enums::User::User(u) = u_enum {
            peer_infos.push(PeerInfo::User {
                id: u.id,
                auth: u.access_hash.map(PeerAuth::from_hash),
                bot: Some(u.bot),
                is_self: Some(u.is_self),
            });
            user_map.insert(u.id, u);
        }
    }

    for c_enum in chats {
        match &c_enum {
            tl::enums::Chat::Chat(c) => {
                peer_infos.push(PeerInfo::Chat { id: c.id });
                chat_map.insert(c.id, c_enum);
            }
            tl::enums::Chat::Channel(c) => {
                let kind = if c.broadcast {
                    ChannelKind::Broadcast
                } else if c.gigagroup {
                    ChannelKind::Gigagroup
                } else {
                    ChannelKind::Megagroup
                };
                peer_infos.push(PeerInfo::Channel {
                    id: c.id,
                    auth: c.access_hash.map(PeerAuth::from_hash),
                    kind: Some(kind),
                });
                chat_map.insert(c.id, c_enum);
            }
            _ => {}
        }
    }

    if !peer_infos.is_empty() {
        let _ = session.cache_peers(peer_infos).await;
    }

    for m_enum in messages {
        if let tl::enums::Message::Message(m) = m_enum {
            msg_map.insert(m.id, m);
        }
    }

    for d_enum in dialogs {
        let tl::enums::Dialog::Dialog(d) = d_enum else {
            continue;
        };
        let (peer_id, access_hash, kind, title, username, member_count) = match d.peer {
            tl::enums::Peer::User(p) => {
                let Some(bot_id) = PeerId::user(p.user_id).and_then(PeerId::bot_api_dialog_id)
                else {
                    continue;
                };
                if let Some(u) = user_map.get(&p.user_id) {
                    let mut name = u.first_name.clone().unwrap_or_default();
                    if let Some(last) = u.last_name.as_deref() {
                        if !last.is_empty() {
                            if !name.is_empty() {
                                name.push(' ');
                            }
                            name.push_str(last);
                        }
                    }
                    if name.is_empty() {
                        name = format!("User {}", u.id);
                    }
                    (
                        bot_id,
                        u.access_hash.unwrap_or(0),
                        ChatKind::User,
                        name,
                        u.username.clone(),
                        None,
                    )
                } else {
                    (bot_id, 0, ChatKind::User, format!("User {}", p.user_id), None, None)
                }
            }
            tl::enums::Peer::Chat(p) => {
                let Some(bot_id) = PeerId::chat(p.chat_id).and_then(PeerId::bot_api_dialog_id)
                else {
                    continue;
                };
                if let Some(tl::enums::Chat::Chat(c)) = chat_map.get(&p.chat_id) {
                    (
                        bot_id,
                        0,
                        ChatKind::Group,
                        c.title.clone(),
                        None,
                        Some(c.participants_count),
                    )
                } else {
                    (bot_id, 0, ChatKind::Group, format!("Group {}", p.chat_id), None, None)
                }
            }
            tl::enums::Peer::Channel(p) => {
                let Some(bot_id) =
                    PeerId::channel(p.channel_id).and_then(PeerId::bot_api_dialog_id)
                else {
                    continue;
                };
                if let Some(tl::enums::Chat::Channel(c)) = chat_map.get(&p.channel_id) {
                    let kind = if c.broadcast {
                        ChatKind::Channel
                    } else {
                        ChatKind::Group
                    };
                    (
                        bot_id,
                        c.access_hash.unwrap_or(0),
                        kind,
                        c.title.clone(),
                        c.username.clone(),
                        c.participants_count,
                    )
                } else {
                    (
                        bot_id,
                        0,
                        ChatKind::Channel,
                        format!("Channel {}", p.channel_id),
                        None,
                        None,
                    )
                }
            }
        };

        let (preview, ts, sender_prefix, is_out) = if let Some(m) = msg_map.get(&d.top_message) {
            let text = if !m.message.is_empty() {
                m.message.clone()
            } else if m.media.is_some() {
                "[Media]".to_string()
            } else {
                "[Message]".to_string()
            };
            let prefix = if m.out {
                if kind == ChatKind::Group {
                    Some("You".to_string())
                } else {
                    None
                }
            } else if kind == ChatKind::Group {
                m.from_id.as_ref().and_then(|from| match from {
                    tl::enums::Peer::User(u) => user_map
                        .get(&u.user_id)
                        .and_then(|usr| usr.first_name.clone()),
                    _ => None,
                })
            } else {
                None
            };
            (text, m.date as i64, prefix, m.out)
        } else {
            (String::new(), 0, None, false)
        };

        let summary = ChatSummary {
            peer_id,
            access_hash,
            kind,
            folder_id: 1,
            title,
            username,
            member_count,
            pinned_message: None,
            unread_count: d.unread_count,
            last_sender_prefix: sender_prefix,
            last_is_outgoing: is_out,
            last_message_preview: preview,
            last_timestamp: ts,
            deleted_count: 0,
            edited_count: 0,
            pinned: d.pinned,
        };
        let _ = store.upsert_chat(summary);
    }
}

async fn load_and_emit_contacts(
    client: &Client,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let Ok(tl::enums::contacts::Contacts::Contacts(res)) = client
        .invoke(&tl::functions::contacts::GetContacts { hash: 0 })
        .await
    else {
        return;
    };

    let mut contacts = Vec::new();
    for user_enum in res.users {
        if let tl::enums::User::User(u) = user_enum {
            let mut name = u.first_name.clone().unwrap_or_default();
            if let Some(last) = u.last_name.as_deref() {
                if !last.is_empty() {
                    if !name.is_empty() {
                        name.push(' ');
                    }
                    name.push_str(last);
                }
            }
            if name.is_empty() {
                name = format!("User {}", u.id);
            }
            let (status_text, is_online) = match u.status {
                Some(tl::enums::UserStatus::Online(_)) => ("online".to_string(), true),
                Some(tl::enums::UserStatus::Recently(_)) => ("last seen recently".to_string(), false),
                Some(tl::enums::UserStatus::LastWeek(_)) => ("last seen within a week".to_string(), false),
                Some(tl::enums::UserStatus::LastMonth(_)) => ("last seen within a month".to_string(), false),
                Some(tl::enums::UserStatus::Offline(o)) => (
                    format!("last seen {}", crate::models::format_time_short(o.was_online as i64)),
                    false,
                ),
                _ => ("last seen a long time ago".to_string(), false),
            };
            contacts.push(ContactEntry {
                peer_id: u.id,
                access_hash: u.access_hash.unwrap_or(0),
                name,
                username: u.username,
                status_text,
                is_online,
                mutual: u.mutual_contact,
            });
        }
    }
    contacts.sort_by(|a, b| b.is_online.cmp(&a.is_online).then_with(|| a.name.cmp(&b.name)));
    let _ = evt_tx.send(BackendEvent::ContactsUpdated(contacts));
    repaint_ctx.request_repaint();
}

async fn enforce_offline(client: &Client) -> Result<(), InvocationError> {
    let _ = client
        .invoke(&tl::functions::account::UpdateStatus { offline: true })
        .await?;
    Ok(())
}

fn emit_stats(
    store: &ArchiveStore,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    if let Ok((total, deleted, edited)) = store.stats() {
        let _ = evt_tx.send(BackendEvent::ArchiveStats {
            total,
            deleted,
            edited,
        });
    }
    repaint_ctx.request_repaint();
}

fn peer_ref_from_summary(chat: &ChatSummary) -> Option<PeerRef> {
    let id = PeerId::from_bot_api_dialog_id(chat.peer_id)?;
    Some(PeerRef {
        id,
        auth: PeerAuth::from_hash(chat.access_hash),
    })
}

fn dialog_to_summary(dialog: &Dialog) -> Option<ChatSummary> {
    let peer = dialog.peer();
    let peer_ref = dialog.peer_ref();
    let peer_id = peer_ref.id.bot_api_dialog_id()?;

    let (kind, title, username, member_count) = match peer {
        Peer::User(u) => {
            let full = u.full_name();
            let kind = if u.is_self() {
                ChatKind::SavedMessages
            } else {
                ChatKind::User
            };
            let title = if u.is_self() {
                "Saved Messages".to_string()
            } else if full.is_empty() {
                format!("User {}", peer_id)
            } else {
                full
            };
            (kind, title, u.username().map(ToString::to_string), None)
        }
        Peer::Group(g) => {
            let count = match &g.raw {
                tl::enums::Chat::Chat(c) => Some(c.participants_count),
                tl::enums::Chat::Channel(c) => c.participants_count,
                _ => None,
            };
            (
                ChatKind::Group,
                g.title().unwrap_or("Group").to_string(),
                g.username().map(ToString::to_string),
                count,
            )
        }
        Peer::Channel(c) => (
            ChatKind::Channel,
            c.title().to_string(),
            c.username().map(ToString::to_string),
            c.raw.participants_count,
        ),
        Peer::Community(c) => (ChatKind::Channel, c.title().to_string(), None, None),
    };

    let (unread_count, pinned, folder_id) = match &dialog.raw {
        tl::enums::Dialog::Dialog(d) => (d.unread_count, d.pinned, d.folder_id.unwrap_or(0)),
        _ => (0, false, 0),
    };

    let (last_message_preview, last_timestamp, last_sender_prefix, last_is_outgoing) =
        match dialog.last_message.as_ref() {
            Some(m) => {
                let preview = if !m.text().is_empty() {
                    m.text().to_string()
                } else {
                    media_label(m).unwrap_or_else(|| "[Message]".to_string())
                };
                let prefix = if m.outgoing() {
                    if kind == ChatKind::Group {
                        Some("You".to_string())
                    } else {
                        None
                    }
                } else if kind == ChatKind::Group {
                    m.sender().and_then(|p| p.name().map(ToString::to_string))
                } else {
                    None
                };
                (preview, m.date().as_second(), prefix, m.outgoing())
            }
            None => (String::new(), 0, None, false),
        };

    Some(ChatSummary {
        peer_id,
        access_hash: peer_ref.auth.hash(),
        kind,
        folder_id,
        title,
        username,
        member_count,
        pinned_message: None,
        unread_count,
        last_sender_prefix,
        last_is_outgoing,
        last_message_preview,
        last_timestamp,
        deleted_count: 0,
        edited_count: 0,
        pinned,
    })
}

fn message_to_stored(msg: &Message, chat_id: i64) -> StoredMessage {
    let sender_name = if msg.outgoing() {
        "You".to_string()
    } else if let Some(sender) = msg.sender() {
        match sender {
            Peer::User(u) => {
                let n = u.full_name();
                if n.is_empty() {
                    format!("User {}", u.id())
                } else {
                    n
                }
            }
            Peer::Group(g) => g.title().unwrap_or("Group").to_string(),
            Peer::Channel(c) => c.title().to_string(),
            Peer::Community(c) => c.title().to_string(),
        }
    } else {
        "Unknown".to_string()
    };

    let reply_to_msg_id = msg.reply_header().and_then(|hdr| match hdr {
        tl::enums::MessageReplyHeader::Header(h) => h.reply_to_msg_id,
        tl::enums::MessageReplyHeader::MessageReplyStoryHeader(_) => None,
    });

    StoredMessage {
        chat_id,
        msg_id: msg.id(),
        sender_name,
        sender_id: msg.sender_id().and_then(PeerId::bot_api_dialog_id),
        text: msg.text().to_string(),
        media_badge: media_label(msg),
        timestamp: msg.date().as_second(),
        is_outgoing: msg.outgoing(),
        reply_to_msg_id,
        is_deleted: false,
        deleted_at: None,
        edit_history: Vec::new(),
    }
}

fn media_label(msg: &Message) -> Option<String> {
    let media = msg.media()?;
    let label = match media {
        Media::Photo(_) => "[Photo]",
        Media::Document(_) => "[Document / Media]",
        Media::Sticker(_) => "[Sticker]",
        Media::Contact(_) => "[Contact]",
        Media::Poll(_) => "[Poll]",
        Media::Geo(_) | Media::GeoLive(_) => "[Location]",
        Media::Dice(_) => "[Dice]",
        Media::Venue(_) => "[Venue]",
        Media::WebPage(_) => "[Link Preview]",
        _ => "[Attachment]",
    };
    Some(label.to_string())
}
