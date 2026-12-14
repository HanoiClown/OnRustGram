use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use grammers_client::Client;
use grammers_client::client::{LoginToken, PasswordToken, SignInError};
use grammers_client::media::Media;
use grammers_client::message::{InputMessage, InputReactions, Message};
use grammers_client::peer::{Dialog, Peer};
use grammers_client::update::Update;
use grammers_mtsender::{ConnectionParams, InvocationError, SenderPool, UpdatesConfiguration};
use grammers_session::Session;
use grammers_session::types::{
    ChannelKind, PeerAuth, PeerId, PeerInfo, PeerRef, UpdateState, UpdatesState,
};
use grammers_session::updates::UpdatesLike;
use grammers_tl_types as tl;
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinHandle;

use crate::models::{
    ActiveSessionEntry, AuthStage, ChatInfoData, ChatKind, ChatMemberInfo, ChatSummary,
    ContactEntry, CustomFolder, ForumTopicEntry, GhostSettings, MyProfileData, PollData,
    PollOptionData, ReactionEntry, StoredMessage, TransferProgress, WebPagePreview,
    is_image_path, is_text_previewable_path, now_unix,
};
use crate::richtext::{entities_from_tl, entities_to_tl, parse_outgoing_markdown};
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
    LoadOlderMessages {
        chat: ChatSummary,
        offset_id: i32,
    },
    SendMessage {
        chat: ChatSummary,
        text: String,
        reply_to: Option<i32>,
    },
    SendFile {
        chat: ChatSummary,
        path: PathBuf,
        caption: String,
        reply_to: Option<i32>,
        send_as_photo: bool,
    },
    SendReaction {
        chat: ChatSummary,
        msg_id: i32,
        emoji: String,
        remove: bool,
    },
    VotePoll {
        chat: ChatSummary,
        msg_id: i32,
        options: Vec<Vec<u8>>,
    },
    ForwardMessages {
        from_chat: ChatSummary,
        to_chat: ChatSummary,
        msg_ids: Vec<i32>,
        drop_author: bool,
    },
    DownloadMedia {
        chat: ChatSummary,
        msg_id: i32,
        dest_dir: PathBuf,
    },
    EditMessage {
        chat: ChatSummary,
        msg_id: i32,
        new_text: String,
    },
    DeleteMessage {
        chat: ChatSummary,
        msg_id: i32,
    },
    PinMessage {
        chat: ChatSummary,
        msg_id: i32,
        text_preview: String,
    },
    CreateGroup {
        title: String,
        members: Vec<(i64, i64)>,
    },
    CreateChannel {
        title: String,
        about: String,
    },
    AddContact {
        first_name: String,
        last_name: String,
        phone: String,
    },
    SetArchived {
        chat: ChatSummary,
        archived: bool,
    },
    MarkAsRead {
        chat: ChatSummary,
    },
    MarkAllRead,
    LoadChatInfo {
        chat: ChatSummary,
    },
    LoadDialogFilters,
    LoadForumTopics {
        chat: ChatSummary,
    },
    SearchGlobal {
        query: String,
    },
    LoadMyProfile,
    UpdateProfile {
        first_name: String,
        last_name: String,
        bio: String,
    },
    UpdateUsername {
        username: String,
    },
    SwitchAccount {
        session_path: PathBuf,
        store: ArchiveStore,
        api_id: i32,
    },
    UpdateProxy(Option<String>),
    SetSessionCryptoKey(Option<[u8; 32]>),
    LoadActiveSessions,
    TerminateSession {
        hash: i64,
    },
    TerminateOtherSessions,
    UpdateGhostSettings(GhostSettings),
    UpdateAutoDownload(bool),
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
    OlderMessagesLoaded {
        chat_id: i64,
        fetched_count: usize,
        messages: Vec<StoredMessage>,
    },
    TypingIndicator {
        chat_id: i64,
        sender_name: String,
        action: String,
    },
    ChatInfoLoaded(ChatInfoData),
    DialogFiltersUpdated(Vec<CustomFolder>),
    ForumTopicsLoaded {
        chat_id: i64,
        topics: Vec<ForumTopicEntry>,
    },
    GlobalSearchResults {
        query: String,
        results: Vec<ChatSummary>,
    },
    MyProfileLoaded(MyProfileData),
    ActiveSessionsLoaded(Vec<ActiveSessionEntry>),
    TransferProgress(TransferProgress),
    TransferFinished {
        chat_id: i64,
        msg_id: i32,
    },
    IncomingNotification {
        chat_id: i64,
        title: String,
        sender: String,
        preview: String,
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
        updates_rx: mpsc::Receiver<UpdatesLike>,
    },
    QrPasswordRequired {
        conn_id: u64,
        token: PasswordToken,
        updates_rx: mpsc::Receiver<UpdatesLike>,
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

fn onrustgram_connection_params(proxy_url: Option<String>) -> ConnectionParams {
    ConnectionParams {
        device_model: "OnRustGram Desktop".to_string(),
        system_version: "Windows 11".to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        system_lang_code: "en".to_string(),
        lang_code: "en".to_string(),
        proxy_url,
        ..ConnectionParams::default()
    }
}

struct ProgressReader<R> {
    inner: R,
    chat_id: i64,
    msg_id: i32,
    file_name: String,
    transferred: u64,
    total: u64,
    last_emitted: u64,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: egui::Context,
}

impl<R: AsyncRead + Unpin> AsyncRead for ProgressReader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let res = Pin::new(&mut self.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &res {
            let delta = (buf.filled().len() - before) as u64;
            if delta > 0 {
                self.transferred += delta;
                if self.transferred - self.last_emitted >= 64 * 1024
                    || self.transferred >= self.total
                {
                    self.last_emitted = self.transferred;
                    let _ = self.evt_tx.send(BackendEvent::TransferProgress(TransferProgress {
                        chat_id: self.chat_id,
                        msg_id: self.msg_id,
                        file_name: self.file_name.clone(),
                        transferred: self.transferred,
                        total: self.total.max(1),
                        is_upload: true,
                    }));
                    self.repaint_ctx.request_repaint();
                }
            }
        }
        res
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_telegram_backend(
    runtime: &tokio::runtime::Runtime,
    mut store: ArchiveStore,
    data_dir: PathBuf,
    mut session_path: PathBuf,
    initial_ghost: GhostSettings,
    initial_auto_download: bool,
    initial_proxy: Option<String>,
    repaint_ctx: egui::Context,
) -> (
    mpsc::UnboundedSender<BackendCommand>,
    mpsc::UnboundedReceiver<BackendEvent>,
) {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<BackendEvent>();
    let (int_tx, mut int_rx) = mpsc::unbounded_channel::<InternalEvent>();
    let ghost_state = Arc::new(RwLock::new(initial_ghost));
    let auto_download_flag = Arc::new(AtomicBool::new(initial_auto_download));
    let media_sem = Arc::new(Semaphore::new(4));
    let in_flight_media: Arc<Mutex<HashSet<(i64, i32)>>> = Arc::new(Mutex::new(HashSet::new()));
    let in_flight_avatars: Arc<Mutex<HashSet<i64>>> = Arc::new(Mutex::new(HashSet::new()));
    let media_cache_dir = data_dir.join("cache").join("media");
    let avatar_cache_dir = data_dir.join("cache").join("avatars");
    let mut proxy_url = initial_proxy;
    let mut session_crypto_key: Option<[u8; 32]> = None;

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
                        InternalEvent::QrAuthorized { conn_id, updates_rx } => {
                            if let Some(conn) = active.as_mut() {
                                if conn.conn_id == conn_id {
                                    conn.abort_qr();
                                    conn.updates_rx = Some(updates_rx);
                                    finish_authorization(
                                        conn,
                                        &store,
                                        &ghost_state,
                                        &auto_download_flag,
                                        &media_cache_dir,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_media,
                                        &in_flight_avatars,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                            }
                        }
                        InternalEvent::QrPasswordRequired { conn_id, token, updates_rx } => {
                            if let Some(conn) = active.as_mut() {
                                if conn.conn_id == conn_id {
                                    conn.abort_qr();
                                    conn.updates_rx = Some(updates_rx);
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
                        BackendCommand::UpdateAutoDownload(enabled) => {
                            auto_download_flag.store(enabled, Ordering::Relaxed);
                        }

                        BackendCommand::UpdateProxy(new_proxy) => {
                            proxy_url = new_proxy;
                        }

                        BackendCommand::SetSessionCryptoKey(new_key) => {
                            session_crypto_key = new_key;
                            if let Some(conn) = active.as_ref() {
                                let _ = conn.session.set_crypto_key(new_key);
                            }
                        }

                        BackendCommand::LoadActiveSessions => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_authorizations(&conn.client, &evt_tx, &repaint_ctx).await;
                        }

                        BackendCommand::TerminateSession { hash } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            match conn
                                .client
                                .invoke(&tl::functions::account::ResetAuthorization { hash })
                                .await
                            {
                                Ok(_) => {
                                    emit(BackendEvent::Status("Session terminated.".into()));
                                    load_and_emit_authorizations(
                                        &conn.client,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to terminate session: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::TerminateOtherSessions => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            match conn
                                .client
                                .invoke(&tl::functions::auth::ResetAuthorizations {})
                                .await
                            {
                                Ok(_) => {
                                    emit(BackendEvent::Status(
                                        "Terminated all other Telegram sessions.".into(),
                                    ));
                                    load_and_emit_authorizations(
                                        &conn.client,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to terminate other sessions: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::SwitchAccount {
                            session_path: new_sess_path,
                            store: new_store,
                            api_id,
                        } => {
                            if let Some(prev) = active.take() {
                                prev.shutdown();
                            }
                            session_path = new_sess_path;
                            store = new_store;
                            if let Ok(chats) = store.list_chats() {
                                emit(BackendEvent::DialogsUpdated(chats));
                            }
                            emit_stats(&store, &evt_tx, &repaint_ctx);

                            let loaded = FileSession::load_or_create_with_key(
                                &session_path,
                                session_crypto_key,
                            );
                            if loaded.has_saved_auth() {
                                conn_gen = conn_gen.wrapping_add(1);
                                let this_gen = conn_gen;
                                emit(BackendEvent::AuthChanged(AuthStage::Connecting(
                                    "Switching Telegram account...".into(),
                                )));
                                let session = Arc::new(loaded);
                                let pool = SenderPool::with_configuration(
                                    Arc::clone(&session),
                                    api_id,
                                    onrustgram_connection_params(proxy_url.clone()),
                                );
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
                                            &auto_download_flag,
                                            &media_cache_dir,
                                            &avatar_cache_dir,
                                            &media_sem,
                                            &in_flight_media,
                                            &in_flight_avatars,
                                            &evt_tx,
                                            &repaint_ctx,
                                        )
                                        .await;
                                        active = Some(conn);
                                    }
                                    Ok(false) => {
                                        runner_task.abort();
                                        emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                    }
                                    Err(err) => {
                                        runner_task.abort();
                                        emit(BackendEvent::AuthChanged(AuthStage::Disconnected));
                                        emit(BackendEvent::Error(format_api_error(
                                            "Account switch failed",
                                            &err,
                                        )));
                                    }
                                }
                            } else {
                                emit(BackendEvent::AuthChanged(AuthStage::DemoMode));
                                emit(BackendEvent::Status(
                                    "Switched account slot. Sign in via QR or phone to link it.".into(),
                                ));
                            }
                        }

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

                            let session = Arc::new(FileSession::load_or_create_with_key(
                                &session_path,
                                session_crypto_key,
                            ));
                            let pool = SenderPool::with_configuration(
                                Arc::clone(&session),
                                api_id,
                                onrustgram_connection_params(proxy_url.clone()),
                            );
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
                                        &auto_download_flag,
                                        &media_cache_dir,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_media,
                                        &in_flight_avatars,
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
                                            updates_rx,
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
                                        updates_rx: None,
                                        login_token: None,
                                        password_token: None,
                                    });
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

                            let session = Arc::new(FileSession::load_or_create_with_key(
                                &session_path,
                                session_crypto_key,
                            ));
                            let pool = SenderPool::with_configuration(
                                Arc::clone(&session),
                                api_id,
                                onrustgram_connection_params(proxy_url.clone()),
                            );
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
                                        &auto_download_flag,
                                        &media_cache_dir,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_media,
                                        &in_flight_avatars,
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
                                        &auto_download_flag,
                                        &media_cache_dir,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_media,
                                        &in_flight_avatars,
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
                                        &auto_download_flag,
                                        &media_cache_dir,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_media,
                                        &in_flight_avatars,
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
                                &avatar_cache_dir,
                                &media_sem,
                                &in_flight_avatars,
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
                                let auto_dl = auto_download_flag.load(Ordering::Relaxed);
                                let mut to_auto_download: Vec<Message> = Vec::new();
                                while let Ok(Some(msg)) = iter.next().await {
                                    let mut stored = message_to_stored(&msg, chat.peer_id);
                                    if let Some(cached_path) =
                                        existing_cached_media(&media_cache_dir, &msg, chat.peer_id)
                                    {
                                        stored.attachment_path =
                                            Some(cached_path.to_string_lossy().into_owned());
                                        stored.has_remote_media = false;
                                    } else if (auto_dl || ghost.save_deleted_messages)
                                        && should_auto_download_media(&msg)
                                    {
                                        to_auto_download.push(msg.clone());
                                    }
                                    let _ = store.upsert_message(stored, ghost.save_edit_history);
                                    fetched += 1;
                                }

                                // Background auto-download photos, stickers, voice, and small text/code files!
                                for dl_msg in to_auto_download {
                                    spawn_auto_media_download(
                                        dl_msg,
                                        chat.peer_id,
                                        media_cache_dir.clone(),
                                        store.clone(),
                                        Arc::clone(&media_sem),
                                        Arc::clone(&in_flight_media),
                                        evt_tx.clone(),
                                        repaint_ctx.clone(),
                                    );
                                }

                                if let Ok(Some(pinned)) = conn.client.get_pinned_message(peer_ref).await {
                                    let pinned_text = if !pinned.text().is_empty() {
                                        pinned.text().replace('\n', " ")
                                    } else {
                                        media_label(&pinned).unwrap_or_else(|| "Pinned message".into())
                                    };
                                    let _ = store.set_chat_pinned_message_with_id(
                                        chat.peer_id,
                                        Some(pinned.id()),
                                        Some(pinned_text),
                                    );
                                }

                                if !ghost.suppress_read_receipts_for(chat.peer_id) {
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

                        BackendCommand::LoadOlderMessages { chat, offset_id } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let ghost = ghost_state
                                .read()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            if let Some(peer_ref) = peer_ref_from_summary(&chat) {
                                let mut iter = conn
                                    .client
                                    .iter_messages(peer_ref)
                                    .offset_id(offset_id)
                                    .limit(50);
                                let mut fetched = 0usize;
                                let auto_dl = auto_download_flag.load(Ordering::Relaxed);
                                let mut to_auto_download: Vec<Message> = Vec::new();
                                while let Ok(Some(msg)) = iter.next().await {
                                    let mut stored = message_to_stored(&msg, chat.peer_id);
                                    if let Some(cached_path) =
                                        existing_cached_media(&media_cache_dir, &msg, chat.peer_id)
                                    {
                                        stored.attachment_path =
                                            Some(cached_path.to_string_lossy().into_owned());
                                        stored.has_remote_media = false;
                                    } else if (auto_dl || ghost.save_deleted_messages)
                                        && should_auto_download_media(&msg)
                                    {
                                        to_auto_download.push(msg.clone());
                                    }
                                    let _ = store.upsert_message(stored, ghost.save_edit_history);
                                    fetched += 1;
                                }
                                for dl_msg in to_auto_download {
                                    spawn_auto_media_download(
                                        dl_msg,
                                        chat.peer_id,
                                        media_cache_dir.clone(),
                                        store.clone(),
                                        Arc::clone(&media_sem),
                                        Arc::clone(&in_flight_media),
                                        evt_tx.clone(),
                                        repaint_ctx.clone(),
                                    );
                                }
                                if let Ok(messages) = store.get_messages(chat.peer_id) {
                                    emit(BackendEvent::OlderMessagesLoaded {
                                        chat_id: chat.peer_id,
                                        fetched_count: fetched,
                                        messages,
                                    });
                                }
                                emit_stats(&store, &evt_tx, &repaint_ctx);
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
                            let (plain, parsed_entities) = parse_outgoing_markdown(&text);
                            let tl_entities = entities_to_tl(&plain, &parsed_entities);
                            let mut input = InputMessage::new().text(plain);
                            if !tl_entities.is_empty() {
                                input = input.fmt_entities(tl_entities);
                            }
                            if let Some(reply_id) = reply_to {
                                input = input.reply_to(Some(reply_id));
                            }
                            match conn.client.send_message(peer_ref, input).await {
                                Ok(sent) => {
                                    let stored = message_to_stored(&sent, chat.peer_id);
                                    let _ = store.upsert_message(stored, ghost.save_edit_history);
                                    let _ = store.set_chat_draft(chat.peer_id, None);
                                    if ghost.mark_read_after_reply
                                        || !ghost.suppress_read_receipts_for(chat.peer_id)
                                    {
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
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to send message: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::SendFile {
                            chat,
                            path,
                            caption,
                            reply_to,
                            send_as_photo,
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
                            let file_name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("attachment")
                                .to_string();
                            let file_size = std::fs::metadata(&path).ok().map(|m| m.len());
                            let img = is_image_path(&path);

                            emit(BackendEvent::Status(format!("Uploading {file_name}...")));
                            let total_bytes = file_size.unwrap_or(0);
                            let upload_res = match tokio::fs::File::open(&path).await {
                                Ok(file) => {
                                    emit(BackendEvent::TransferProgress(TransferProgress {
                                        chat_id: chat.peer_id,
                                        msg_id: 0,
                                        file_name: file_name.clone(),
                                        transferred: 0,
                                        total: total_bytes.max(1),
                                        is_upload: true,
                                    }));
                                    let mut reader = ProgressReader {
                                        inner: file,
                                        chat_id: chat.peer_id,
                                        msg_id: 0,
                                        file_name: file_name.clone(),
                                        transferred: 0,
                                        total: total_bytes,
                                        last_emitted: 0,
                                        evt_tx: evt_tx.clone(),
                                        repaint_ctx: repaint_ctx.clone(),
                                    };
                                    conn.client
                                        .upload_stream(
                                            &mut reader,
                                            total_bytes as usize,
                                            file_name.clone(),
                                        )
                                        .await
                                }
                                Err(e) => Err(e),
                            };
                            emit(BackendEvent::TransferFinished {
                                chat_id: chat.peer_id,
                                msg_id: 0,
                            });
                            match upload_res {
                                Ok(uploaded) => {
                                    let (plain_cap, parsed_ents) = parse_outgoing_markdown(&caption);
                                    let tl_ents = entities_to_tl(&plain_cap, &parsed_ents);
                                    let mut input = InputMessage::new().text(plain_cap);
                                    if !tl_ents.is_empty() {
                                        input = input.fmt_entities(tl_ents);
                                    }
                                    if let Some(reply_id) = reply_to {
                                        input = input.reply_to(Some(reply_id));
                                    }
                                    input = if send_as_photo && img {
                                        input.photo(uploaded)
                                    } else {
                                        input.file(uploaded)
                                    };
                                    match conn.client.send_message(peer_ref, input).await {
                                        Ok(sent) => {
                                            let mut stored = message_to_stored(&sent, chat.peer_id);
                                            stored.attachment_path = Some(path.to_string_lossy().into_owned());
                                            stored.attachment_name = Some(file_name.clone());
                                            stored.attachment_size = file_size;
                                            stored.attachment_is_image = img;
                                            stored.has_remote_media = false;
                                            let _ = store.upsert_message(stored, ghost.save_edit_history);
                                            let _ = store.set_chat_draft(chat.peer_id, None);
                                            if ghost.mark_read_after_reply
                                                || !ghost.suppress_read_receipts_for(chat.peer_id)
                                            {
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
                                                "Sent {file_name} to {}.",
                                                chat.title
                                            )));
                                        }
                                        Err(err) => {
                                            emit(BackendEvent::Error(format!(
                                                "Failed to send attachment: {err}"
                                            )));
                                        }
                                    }
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to upload {file_name}: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::SendReaction {
                            chat,
                            msg_id,
                            emoji,
                            remove,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            let req = if remove {
                                InputReactions::remove()
                            } else {
                                InputReactions::emoticon(emoji.clone()).add_to_recent()
                            };
                            match conn.client.send_reactions(peer_ref, msg_id, req).await {
                                Ok(()) => {
                                    if let Ok(msgs) = store.get_messages(chat.peer_id) {
                                        if let Some(m) = msgs.into_iter().find(|m| m.msg_id == msg_id) {
                                            let updated = toggle_local_reaction(m.reactions, &emoji, remove);
                                            let _ = store.update_message_reactions(
                                                chat.peer_id,
                                                msg_id,
                                                updated,
                                            );
                                        }
                                    }
                                    if let Ok(messages) = store.get_messages(chat.peer_id) {
                                        emit(BackendEvent::MessagesUpdated {
                                            chat_id: chat.peer_id,
                                            messages,
                                        });
                                    }
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Could not send reaction: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::VotePoll {
                            chat,
                            msg_id,
                            options,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            let req = tl::functions::messages::SendVote {
                                peer: peer_ref.into(),
                                msg_id,
                                options,
                            };
                            match conn.client.invoke(&req).await {
                                Ok(_) => {
                                    // Refresh updated poll totals from Telegram
                                    if let Ok(mut list) =
                                        conn.client.get_messages_by_id(peer_ref, &[msg_id]).await
                                    {
                                        if let Some(Some(msg)) = list.pop() {
                                            if let Some(poll) = extract_poll(&msg) {
                                                let _ = store.update_message_poll(
                                                    chat.peer_id,
                                                    msg_id,
                                                    poll,
                                                );
                                            }
                                        }
                                    }
                                    if let Ok(messages) = store.get_messages(chat.peer_id) {
                                        emit(BackendEvent::MessagesUpdated {
                                            chat_id: chat.peer_id,
                                            messages,
                                        });
                                    }
                                    emit(BackendEvent::Status("Poll vote submitted.".into()));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Poll vote failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::ForwardMessages {
                            from_chat,
                            to_chat,
                            msg_ids,
                            drop_author,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            if msg_ids.is_empty() {
                                continue;
                            }
                            let (Some(from_ref), Some(to_ref)) = (
                                peer_ref_from_summary(&from_chat),
                                peer_ref_from_summary(&to_chat),
                            ) else {
                                continue;
                            };
                            let base_rand = now_unix() * 1_000_000;
                            let random_id: Vec<i64> = msg_ids
                                .iter()
                                .enumerate()
                                .map(|(i, id)| base_rand ^ ((*id as i64) << 16) ^ (i as i64 + 1))
                                .collect();
                            let req = tl::functions::messages::ForwardMessages {
                                silent: false,
                                background: false,
                                with_my_score: false,
                                drop_author,
                                drop_media_captions: false,
                                noforwards: false,
                                allow_paid_floodskip: false,
                                from_ephemeral: false,
                                from_peer: from_ref.into(),
                                id: msg_ids.clone(),
                                random_id,
                                to_peer: to_ref.into(),
                                top_msg_id: None,
                                reply_to: None,
                                schedule_date: None,
                                schedule_repeat_period: None,
                                send_as: None,
                                quick_reply_shortcut: None,
                                effect: None,
                                video_timestamp: None,
                                allow_paid_stars: None,
                                suggested_post: None,
                            };
                            match conn.client.invoke(&req).await {
                                Ok(_) => {
                                    let label = if drop_author {
                                        "without author"
                                    } else {
                                        "with attribution"
                                    };
                                    emit(BackendEvent::Status(format!(
                                        "Forwarded {} message(s) to {} ({label}).",
                                        msg_ids.len(),
                                        to_chat.title
                                    )));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Forward failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::DownloadMedia {
                            chat,
                            msg_id,
                            dest_dir,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            emit(BackendEvent::Status(format!(
                                "Downloading media for message #{msg_id}..."
                            )));
                            match conn.client.get_messages_by_id(peer_ref, &[msg_id]).await {
                                Ok(mut list) => {
                                    if let Some(Some(msg)) = list.pop() {
                                        let _ = crate::crypto::ensure_private_dir(&dest_dir);
                                        let (fname, is_img) = media_filename_hint(&msg, chat.peer_id, msg_id);
                                        let dest_path = dest_dir.join(format!("{}_{}_{fname}", chat.peer_id, msg_id));
                                        let (_, size_hint, _, _) = extract_media_meta(&msg);
                                        let total_hint = size_hint.unwrap_or(0);
                                        if let Some(media) = msg.media() {
                                            let mut dl = conn.client.iter_download(&media);
                                            let dl_res: anyhow::Result<u64> = async {
                                                let mut file = tokio::fs::File::create(&dest_path).await?;
                                                let mut downloaded = 0u64;
                                                let mut last_emit = 0u64;
                                                while let Some(chunk) = dl.next().await? {
                                                    file.write_all(&chunk).await?;
                                                    downloaded += chunk.len() as u64;
                                                    if downloaded - last_emit >= 64 * 1024 {
                                                        last_emit = downloaded;
                                                        emit(BackendEvent::TransferProgress(
                                                            TransferProgress {
                                                                chat_id: chat.peer_id,
                                                                msg_id,
                                                                file_name: fname.clone(),
                                                                transferred: downloaded,
                                                                total: total_hint.max(downloaded).max(1),
                                                                is_upload: false,
                                                            },
                                                        ));
                                                    }
                                                }
                                                file.flush().await?;
                                                Ok(downloaded)
                                            }
                                            .await;
                                            emit(BackendEvent::TransferFinished {
                                                chat_id: chat.peer_id,
                                                msg_id,
                                            });
                                            match dl_res {
                                                Ok(_) => {
                                                    let size = std::fs::metadata(&dest_path).ok().map(|m| m.len());
                                                    let _ = store.update_message_attachment(
                                                        chat.peer_id,
                                                        msg_id,
                                                        dest_path.to_string_lossy().into_owned(),
                                                        fname.clone(),
                                                        size,
                                                        is_img,
                                                    );
                                                    if let Ok(messages) = store.get_messages(chat.peer_id) {
                                                        emit(BackendEvent::MessagesUpdated {
                                                            chat_id: chat.peer_id,
                                                            messages,
                                                        });
                                                    }
                                                    emit(BackendEvent::Status(format!(
                                                        "Downloaded {fname}."
                                                    )));
                                                }
                                                Err(err) => {
                                                    let _ = std::fs::remove_file(&dest_path);
                                                    emit(BackendEvent::Error(format!(
                                                        "Download failed: {err}"
                                                    )));
                                                }
                                            }
                                        } else {
                                            emit(BackendEvent::Error(
                                                "Message has no downloadable media.".into(),
                                            ));
                                        }
                                    }
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Could not fetch message media: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::EditMessage {
                            chat,
                            msg_id,
                            new_text,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let ghost = ghost_state
                                .read()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            let (plain_edit, parsed_ents) = parse_outgoing_markdown(&new_text);
                            let tl_ents = entities_to_tl(&plain_edit, &parsed_ents);
                            let mut edit_input = InputMessage::new().text(plain_edit.clone());
                            if !tl_ents.is_empty() {
                                edit_input = edit_input.fmt_entities(tl_ents);
                            }
                            match conn
                                .client
                                .edit_message(peer_ref, msg_id, edit_input)
                                .await
                            {
                                Ok(()) => {
                                    if let Ok(msgs) = store.get_messages(chat.peer_id) {
                                        if let Some(mut m) = msgs.into_iter().find(|m| m.msg_id == msg_id) {
                                            m.text = plain_edit;
                                            m.entities = parsed_ents;
                                            let _ = store.upsert_message(m, ghost.save_edit_history);
                                        }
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
                                    emit(BackendEvent::Status(format!("Edited message #{msg_id}.")));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Edit failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::DeleteMessage { chat, msg_id } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let ghost = ghost_state
                                .read()
                                .map(|g| g.clone())
                                .unwrap_or_default();
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            match conn.client.delete_messages(peer_ref, &[msg_id]).await {
                                Ok(_) => {
                                    let channel_arg = if chat.kind == ChatKind::Channel {
                                        Some(chat.peer_id)
                                    } else {
                                        None
                                    };
                                    let _ = store.mark_messages_deleted(
                                        channel_arg,
                                        &[msg_id],
                                        ghost.save_deleted_messages,
                                    );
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
                                    emit(BackendEvent::Status(format!("Deleted message #{msg_id}.")));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Delete failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::PinMessage {
                            chat,
                            msg_id,
                            text_preview,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let Some(peer_ref) = peer_ref_from_summary(&chat) else {
                                continue;
                            };
                            match conn.client.pin_message(peer_ref, msg_id).await {
                                Ok(()) => {
                                    let _ = store.set_chat_pinned_message_with_id(
                                        chat.peer_id,
                                        Some(msg_id),
                                        Some(text_preview),
                                    );
                                    if let Ok(chats) = store.list_chats() {
                                        emit(BackendEvent::DialogsUpdated(chats));
                                    }
                                    emit(BackendEvent::Status(format!("Pinned message #{msg_id}.")));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!("Pin failed: {err}")));
                                }
                            }
                        }

                        BackendCommand::CreateGroup { title, members } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let result: Result<(), InvocationError> = if members.is_empty() {
                                conn.client
                                    .invoke(&tl::functions::channels::CreateChannel {
                                        broadcast: false,
                                        megagroup: true,
                                        for_import: false,
                                        forum: false,
                                        title: title.clone(),
                                        about: String::new(),
                                        geo_point: None,
                                        address: None,
                                        ttl_period: None,
                                    })
                                    .await
                                    .map(|_| ())
                            } else {
                                let users = members
                                    .into_iter()
                                    .map(|(uid, hash)| {
                                        tl::enums::InputUser::User(tl::types::InputUser {
                                            user_id: uid,
                                            access_hash: hash,
                                        })
                                    })
                                    .collect();
                                conn.client
                                    .invoke(&tl::functions::messages::CreateChat {
                                        users,
                                        title: title.clone(),
                                        ttl_period: None,
                                    })
                                    .await
                                    .map(|_| ())
                            };
                            match result {
                                Ok(()) => {
                                    load_and_emit_dialogs(
                                        &conn.client,
                                        &conn.session,
                                        &store,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_avatars,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    emit(BackendEvent::Status(format!("Created group '{title}'.")));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Could not create group: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::CreateChannel { title, about } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            match conn
                                .client
                                .invoke(&tl::functions::channels::CreateChannel {
                                    broadcast: true,
                                    megagroup: false,
                                    for_import: false,
                                    forum: false,
                                    title: title.clone(),
                                    about,
                                    geo_point: None,
                                    address: None,
                                    ttl_period: None,
                                })
                                .await
                            {
                                Ok(_) => {
                                    load_and_emit_dialogs(
                                        &conn.client,
                                        &conn.session,
                                        &store,
                                        &avatar_cache_dir,
                                        &media_sem,
                                        &in_flight_avatars,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    emit(BackendEvent::Status(format!(
                                        "Created channel '{title}'."
                                    )));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Could not create channel: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::AddContact {
                            first_name,
                            last_name,
                            phone,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let req = tl::functions::contacts::ImportContacts {
                                contacts: vec![tl::enums::InputContact::InputPhoneContact(
                                    tl::types::InputPhoneContact {
                                        client_id: now_unix(),
                                        phone: phone.clone(),
                                        first_name: first_name.clone(),
                                        last_name: last_name.clone(),
                                        note: None,
                                    },
                                )],
                            };
                            match conn.client.invoke(&req).await {
                                Ok(_) => {
                                    load_and_emit_contacts(&conn.client, &evt_tx, &repaint_ctx).await;
                                    emit(BackendEvent::Status(format!(
                                        "Added contact {first_name} {last_name}."
                                    )));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Could not add contact: {err}"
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

                        BackendCommand::LoadChatInfo { chat } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_chat_info(&conn.client, &chat, &evt_tx, &repaint_ctx).await;
                        }

                        BackendCommand::LoadDialogFilters => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_dialog_filters(&conn.client, &evt_tx, &repaint_ctx).await;
                        }

                        BackendCommand::LoadForumTopics { chat } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_forum_topics(&conn.client, &chat, &evt_tx, &repaint_ctx).await;
                        }

                        BackendCommand::SearchGlobal { query } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            search_global_and_emit(
                                &conn.client,
                                &conn.session,
                                &query,
                                &avatar_cache_dir,
                                &evt_tx,
                                &repaint_ctx,
                            )
                            .await;
                        }

                        BackendCommand::LoadMyProfile => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            load_and_emit_my_profile(
                                &conn.client,
                                &conn.session,
                                &avatar_cache_dir,
                                &evt_tx,
                                &repaint_ctx,
                            )
                            .await;
                        }

                        BackendCommand::UpdateProfile {
                            first_name,
                            last_name,
                            bio,
                        } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let req = tl::functions::account::UpdateProfile {
                                first_name: Some(first_name),
                                last_name: Some(last_name),
                                about: Some(bio),
                            };
                            match conn.client.invoke(&req).await {
                                Ok(_) => {
                                    load_and_emit_my_profile(
                                        &conn.client,
                                        &conn.session,
                                        &avatar_cache_dir,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    emit(BackendEvent::Status("Profile updated on Telegram!".into()));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to update profile: {err}"
                                    )));
                                }
                            }
                        }

                        BackendCommand::UpdateUsername { username } => {
                            let Some(conn) = active.as_ref() else {
                                continue;
                            };
                            let clean = username.trim().trim_start_matches('@').to_string();
                            let req = tl::functions::account::UpdateUsername { username: clean };
                            match conn.client.invoke(&req).await {
                                Ok(_) => {
                                    load_and_emit_my_profile(
                                        &conn.client,
                                        &conn.session,
                                        &avatar_cache_dir,
                                        &evt_tx,
                                        &repaint_ctx,
                                    )
                                    .await;
                                    emit(BackendEvent::Status(
                                        "Username updated on Telegram!".into(),
                                    ));
                                }
                                Err(err) => {
                                    emit(BackendEvent::Error(format!(
                                        "Failed to update username: {err}"
                                    )));
                                }
                            }
                        }
                    }
                }
            }
        }
    });

    (cmd_tx, evt_rx)
}

fn contains_login_token_update(u: &UpdatesLike) -> bool {
    let UpdatesLike::Updates(updates) = u else {
        return false;
    };
    match updates {
        tl::enums::Updates::UpdateShort(s) => matches!(s.update, tl::enums::Update::LoginToken),
        tl::enums::Updates::Updates(u) => u
            .updates
            .iter()
            .any(|item| matches!(item, tl::enums::Update::LoginToken)),
        tl::enums::Updates::Combined(c) => c
            .updates
            .iter()
            .any(|item| matches!(item, tl::enums::Update::LoginToken)),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_qr_login_loop(
    conn_id: u64,
    api_id: i32,
    api_hash: String,
    client: Client,
    session: Arc<FileSession>,
    mut updates_rx: mpsc::Receiver<UpdatesLike>,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    int_tx: mpsc::UnboundedSender<InternalEvent>,
    repaint_ctx: egui::Context,
) {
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
                let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::QrReady {
                    login_url,
                    expires: t.expires,
                }));
                repaint_ctx.request_repaint();

                // Hold the QR code rock-solid until EITHER Telegram pushes UpdateLoginToken
                // (instantaneous when scanned on mobile!) OR the token expires (~28s).
                let wait_secs = ((t.expires as i64) - now_unix() - 2).clamp(5, 28) as u64;
                let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs);
                loop {
                    tokio::select! {
                        maybe_upd = updates_rx.recv() => {
                            match maybe_upd {
                                Some(upd) if contains_login_token_update(&upd) => {
                                    // Phone scanned and approved! Re-export immediately to finalize.
                                    break;
                                }
                                Some(_) => {
                                    // Ignore unrelated pre-auth updates and keep waiting.
                                }
                                None => break,
                            }
                        }
                        _ = tokio::time::sleep_until(deadline) => {
                            break;
                        }
                    }
                }
            }
            Ok(tl::enums::auth::LoginToken::MigrateTo(m)) => {
                let _ = session.set_home_dc_id(m.dc_id).await;
                let import_req = tl::functions::auth::ImportLoginToken { token: m.token };
                match client.invoke_in_dc(m.dc_id, &import_req).await {
                    Ok(tl::enums::auth::LoginToken::Success(s)) => {
                        complete_qr_session(&client, &session, s.authorization).await;
                        let _ = int_tx.send(InternalEvent::QrAuthorized {
                            conn_id,
                            updates_rx,
                        });
                        return;
                    }
                    Ok(tl::enums::auth::LoginToken::Token(t)) => {
                        let encoded = URL_SAFE_NO_PAD.encode(&t.token);
                        let login_url = format!("tg://login?token={encoded}");
                        let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::QrReady {
                            login_url,
                            expires: t.expires,
                        }));
                        repaint_ctx.request_repaint();
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                    Ok(tl::enums::auth::LoginToken::MigrateTo(_)) => {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                    Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                        fetch_and_send_2fa(
                            &client,
                            conn_id,
                            updates_rx,
                            &evt_tx,
                            &int_tx,
                            &repaint_ctx,
                        )
                        .await;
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
                let _ = int_tx.send(InternalEvent::QrAuthorized {
                    conn_id,
                    updates_rx,
                });
                return;
            }
            Err(err) if err.is("SESSION_PASSWORD_NEEDED") => {
                fetch_and_send_2fa(
                    &client,
                    conn_id,
                    updates_rx,
                    &evt_tx,
                    &int_tx,
                    &repaint_ctx,
                )
                .await;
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
    updates_rx: mpsc::Receiver<UpdatesLike>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    int_tx: &mpsc::UnboundedSender<InternalEvent>,
    repaint_ctx: &egui::Context,
) {
    match client.invoke(&tl::functions::account::GetPassword {}).await {
        Ok(pw_enum) => {
            let pw: tl::types::account::Password = pw_enum.into();
            let token = PasswordToken::new(pw);
            let _ = int_tx.send(InternalEvent::QrPasswordRequired {
                conn_id,
                token,
                updates_rx,
            });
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
            "{prefix}: Telegram rate-limited this API key ({err}). Open 'API Settings' below and paste your free API ID & Hash from my.telegram.org/apps."
        )
    } else {
        format!("{prefix}: {err}")
    }
}

#[allow(clippy::too_many_arguments)]
async fn finish_authorization(
    conn: &mut ActiveConnection,
    store: &ArchiveStore,
    ghost_state: &Arc<RwLock<GhostSettings>>,
    auto_download_flag: &Arc<AtomicBool>,
    media_cache_dir: &Path,
    avatar_cache_dir: &Path,
    media_sem: &Arc<Semaphore>,
    in_flight_media: &Arc<Mutex<HashSet<(i64, i32)>>>,
    in_flight_avatars: &Arc<Mutex<HashSet<i64>>>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    // Purge seeded offline sandbox chats so only real Telegram dialogs appear
    let _ = store.purge_demo_sandbox();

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

    load_and_emit_dialogs(
        &conn.client,
        &conn.session,
        store,
        avatar_cache_dir,
        media_sem,
        in_flight_avatars,
        evt_tx,
        repaint_ctx,
    )
    .await;
    load_and_emit_contacts(&conn.client, evt_tx, repaint_ctx).await;
    load_and_emit_dialog_filters(&conn.client, evt_tx, repaint_ctx).await;
    load_and_emit_my_profile(
        &conn.client,
        &conn.session,
        avatar_cache_dir,
        evt_tx,
        repaint_ctx,
    )
    .await;

    if let Some(updates_rx) = conn.updates_rx.take() {
        let client = conn.client.clone();
        let store = store.clone();
        let ghost_state = Arc::clone(ghost_state);
        let auto_download_flag = Arc::clone(auto_download_flag);
        let media_cache_dir = media_cache_dir.to_path_buf();
        let media_sem = Arc::clone(media_sem);
        let in_flight_media = Arc::clone(in_flight_media);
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
                            &auto_download_flag,
                            &media_cache_dir,
                            &media_sem,
                            &in_flight_media,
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
        "Signed in as {user_name}. Ghost Mode, Anti-Delete & auto media previews active."
    )));
    repaint_ctx.request_repaint();
}

#[allow(clippy::too_many_arguments)]
async fn handle_live_update(
    client: &Client,
    update: Update,
    store: &ArchiveStore,
    ghost_state: &Arc<RwLock<GhostSettings>>,
    auto_download_flag: &Arc<AtomicBool>,
    media_cache_dir: &Path,
    media_sem: &Arc<Semaphore>,
    in_flight_media: &Arc<Mutex<HashSet<(i64, i32)>>>,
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
            let mut stored = message_to_stored(&msg, chat_id);
            if let Some(cached) = existing_cached_media(media_cache_dir, &msg, chat_id) {
                stored.attachment_path = Some(cached.to_string_lossy().into_owned());
                stored.has_remote_media = false;
            } else if (auto_download_flag.load(Ordering::Relaxed) || ghost.save_deleted_messages)
                && should_auto_download_media(&msg)
            {
                // Anti-Recall Media Vault + instant inline previews: cache photo/voice/text files right on arrival!
                spawn_auto_media_download(
                    (*msg).clone(),
                    chat_id,
                    media_cache_dir.to_path_buf(),
                    store.clone(),
                    Arc::clone(media_sem),
                    Arc::clone(in_flight_media),
                    evt_tx.clone(),
                    repaint_ctx.clone(),
                );
            }
            let notify_preview = if !stored.text.is_empty() {
                stored.text.clone()
            } else {
                stored
                    .media_badge
                    .clone()
                    .unwrap_or_else(|| "New message".to_string())
            };
            let notify_sender = stored.sender_name.clone();
            let is_incoming = !stored.is_outgoing;

            // Ensure brand-new chats automatically appear in the sidebar
            if let Ok(existing_chats) = store.list_chats() {
                if !existing_chats.iter().any(|c| c.peer_id == chat_id) {
                    if let Some(peer) = msg.peer() {
                        let (kind, title, username, access_hash) = match peer {
                            Peer::User(u) => (
                                if u.is_self() {
                                    ChatKind::SavedMessages
                                } else {
                                    ChatKind::User
                                },
                                {
                                    let n = u.full_name();
                                    if n.is_empty() {
                                        format!("User {chat_id}")
                                    } else {
                                        n
                                    }
                                },
                                u.username().map(ToString::to_string),
                                match &u.raw {
                                    tl::enums::User::User(raw) => raw.access_hash.unwrap_or(0),
                                    _ => 0,
                                },
                            ),
                            Peer::Group(g) => (
                                ChatKind::Group,
                                g.title().unwrap_or("Group").to_string(),
                                g.username().map(ToString::to_string),
                                match &g.raw {
                                    tl::enums::Chat::Channel(c) => c.access_hash.unwrap_or(0),
                                    _ => 0,
                                },
                            ),
                            Peer::Channel(c) => (
                                ChatKind::Channel,
                                c.title().to_string(),
                                c.username().map(ToString::to_string),
                                c.raw.access_hash.unwrap_or(0),
                            ),
                            Peer::Community(c) => {
                                (ChatKind::Channel, c.title().to_string(), None, 0)
                            }
                        };
                        let _ = store.upsert_chat(ChatSummary {
                            peer_id: chat_id,
                            access_hash,
                            kind,
                            title,
                            username,
                            last_message_preview: notify_preview.clone(),
                            last_timestamp: stored.timestamp,
                            unread_count: if is_incoming { 1 } else { 0 },
                            ..Default::default()
                        });
                    }
                }
            }

            let _ = store.upsert_message(stored, ghost.save_edit_history);

            if let Ok(messages) = store.get_messages(chat_id) {
                let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
            }
            if let Ok(chats) = store.list_chats() {
                if is_incoming {
                    let chat_title = chats
                        .iter()
                        .find(|c| c.peer_id == chat_id)
                        .map(|c| c.title.clone())
                        .unwrap_or_else(|| notify_sender.clone());
                    let _ = evt_tx.send(BackendEvent::IncomingNotification {
                        chat_id,
                        title: chat_title,
                        sender: notify_sender,
                        preview: notify_preview,
                    });
                }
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

        Update::Raw(raw) => match raw.raw {
            tl::enums::Update::UserTyping(u) => {
                if let Some(chat_id) = PeerId::user(u.user_id).and_then(PeerId::bot_api_dialog_id) {
                    if let Some(act) = format_typing_action(&u.action) {
                        let _ = evt_tx.send(BackendEvent::TypingIndicator {
                            chat_id,
                            sender_name: String::new(),
                            action: act.to_string(),
                        });
                        repaint_ctx.request_repaint();
                    }
                }
            }
            tl::enums::Update::ChatUserTyping(u) => {
                if let Some(chat_id) = PeerId::chat(u.chat_id).and_then(PeerId::bot_api_dialog_id) {
                    if let Some(act) = format_typing_action(&u.action) {
                        let _ = evt_tx.send(BackendEvent::TypingIndicator {
                            chat_id,
                            sender_name: "Someone".into(),
                            action: act.to_string(),
                        });
                        repaint_ctx.request_repaint();
                    }
                }
            }
            tl::enums::Update::ChannelUserTyping(u) => {
                if let Some(chat_id) =
                    PeerId::channel(u.channel_id).and_then(PeerId::bot_api_dialog_id)
                {
                    if let Some(act) = format_typing_action(&u.action) {
                        let _ = evt_tx.send(BackendEvent::TypingIndicator {
                            chat_id,
                            sender_name: "Someone".into(),
                            action: act.to_string(),
                        });
                        repaint_ctx.request_repaint();
                    }
                }
            }
            tl::enums::Update::MessageReactions(u) => {
                let chat_id = match u.peer {
                    tl::enums::Peer::User(p) => {
                        PeerId::user(p.user_id).and_then(PeerId::bot_api_dialog_id)
                    }
                    tl::enums::Peer::Chat(p) => {
                        PeerId::chat(p.chat_id).and_then(PeerId::bot_api_dialog_id)
                    }
                    tl::enums::Peer::Channel(p) => {
                        PeerId::channel(p.channel_id).and_then(PeerId::bot_api_dialog_id)
                    }
                };
                if let Some(chat_id) = chat_id {
                    let reactions = reactions_from_tl(&u.reactions);
                    let _ = store.update_message_reactions(chat_id, u.msg_id, reactions);
                    if let Ok(messages) = store.get_messages(chat_id) {
                        let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
                        repaint_ctx.request_repaint();
                    }
                }
            }
            _ => {}
        },

        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
async fn load_and_emit_dialogs(
    client: &Client,
    session: &Arc<FileSession>,
    store: &ArchiveStore,
    avatar_cache_dir: &Path,
    media_sem: &Arc<Semaphore>,
    in_flight_avatars: &Arc<Mutex<HashSet<i64>>>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let mut iter = client.iter_dialogs().limit(150);
    let mut avatars_queued = 0usize;
    while let Ok(Some(dialog)) = iter.next().await {
        if matches!(dialog.raw, tl::enums::Dialog::Folder(_)) {
            continue;
        }
        if let Some(mut summary) = dialog_to_summary(&dialog) {
            let av_file = avatar_cache_dir.join(format!("{}.jpg", summary.peer_id));
            if av_file.is_file() {
                summary.avatar_path = Some(av_file.to_string_lossy().into_owned());
            } else if avatars_queued < 40 && summary.kind != ChatKind::SavedMessages {
                avatars_queued += 1;
                spawn_avatar_download(
                    client.clone(),
                    dialog.peer().clone(),
                    summary.peer_id,
                    avatar_cache_dir.to_path_buf(),
                    store.clone(),
                    Arc::clone(media_sem),
                    Arc::clone(in_flight_avatars),
                    evt_tx.clone(),
                    repaint_ctx.clone(),
                );
            }
            let _ = store.upsert_chat(summary.clone());
            if let Some(last) = dialog.last_message.as_ref() {
                let stored = message_to_stored(last, summary.peer_id);
                let _ = store.upsert_message(stored, true);
            }
        }
    }

    load_archived_folder_dialogs(client, session, store, avatar_cache_dir).await;

    if let Ok(chats) = store.list_chats() {
        let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
    }
    emit_stats(store, evt_tx, repaint_ctx);
}

fn should_auto_download_media(msg: &Message) -> bool {
    let Some(media) = msg.media() else {
        return false;
    };
    match media {
        Media::Photo(_) => true,
        Media::Sticker(s) => s.document.size().unwrap_or(0) <= 512 * 1024,
        Media::Document(doc) => {
            let size = doc.size().unwrap_or(0);
            let name = doc.name().unwrap_or("");
            let is_img = doc.mime_type().is_some_and(|m| m.starts_with("image/"))
                || is_image_path(Path::new(name));
            let is_txt = doc.mime_type().is_some_and(|m| {
                m.starts_with("text/") || m == "application/json" || m == "application/toml"
            }) || is_text_previewable_path(Path::new(name));
            let is_audio = doc.mime_type().is_some_and(|m| m.starts_with("audio/"))
                || name.ends_with(".ogg")
                || name.ends_with(".oga")
                || name.ends_with(".mp3");
            (is_img && size <= 8 * 1024 * 1024)
                || (is_txt && size <= 256 * 1024)
                || (is_audio && size <= 4 * 1024 * 1024)
        }
        _ => false,
    }
}

fn existing_cached_media(cache_dir: &Path, msg: &Message, chat_id: i64) -> Option<PathBuf> {
    let (fname, _) = media_filename_hint(msg, chat_id, msg.id());
    let candidate = cache_dir.join(format!("{chat_id}_{}_{fname}", msg.id()));
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_auto_media_download(
    msg: Message,
    chat_id: i64,
    cache_dir: PathBuf,
    store: ArchiveStore,
    sem: Arc<Semaphore>,
    in_flight: Arc<Mutex<HashSet<(i64, i32)>>>,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: egui::Context,
) {
    let key = (chat_id, msg.id());
    {
        let Ok(mut set) = in_flight.lock() else {
            return;
        };
        if !set.insert(key) {
            return;
        }
    }

    tokio::spawn(async move {
        let _permit = sem.acquire_owned().await.ok();
        let _ = std::fs::create_dir_all(&cache_dir);
        let (fname, is_img) = media_filename_hint(&msg, chat_id, msg.id());
        let dest_path = cache_dir.join(format!("{chat_id}_{}_{fname}", msg.id()));
        let ok = if dest_path.is_file() {
            true
        } else {
            matches!(msg.download_media(&dest_path).await, Ok(true))
        };
        if ok {
            let size = std::fs::metadata(&dest_path).ok().map(|m| m.len());
            let _ = store.update_message_attachment(
                chat_id,
                msg.id(),
                dest_path.to_string_lossy().into_owned(),
                fname,
                size,
                is_img,
            );
            if let Ok(messages) = store.get_messages(chat_id) {
                let _ = evt_tx.send(BackendEvent::MessagesUpdated { chat_id, messages });
                repaint_ctx.request_repaint();
            }
        }
        if let Ok(mut set) = in_flight.lock() {
            set.remove(&key);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn spawn_avatar_download(
    client: Client,
    peer: Peer,
    peer_id: i64,
    avatar_dir: PathBuf,
    store: ArchiveStore,
    sem: Arc<Semaphore>,
    in_flight: Arc<Mutex<HashSet<i64>>>,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: egui::Context,
) {
    {
        let Ok(mut set) = in_flight.lock() else {
            return;
        };
        if !set.insert(peer_id) {
            return;
        }
    }

    tokio::spawn(async move {
        let _permit = sem.acquire_owned().await.ok();
        if let Ok(Some(chat_photo)) = peer.photo(false).await {
            let _ = std::fs::create_dir_all(&avatar_dir);
            let dest = avatar_dir.join(format!("{peer_id}.jpg"));
            if client.download_media(&chat_photo, &dest).await.is_ok() && dest.is_file() {
                let _ = store.set_chat_avatar(peer_id, dest.to_string_lossy().into_owned());
                if let Ok(chats) = store.list_chats() {
                    let _ = evt_tx.send(BackendEvent::DialogsUpdated(chats));
                    repaint_ctx.request_repaint();
                }
            }
        }
        if let Ok(mut set) = in_flight.lock() {
            set.remove(&peer_id);
        }
    });
}

async fn load_archived_folder_dialogs(
    client: &Client,
    session: &Arc<FileSession>,
    store: &ArchiveStore,
    avatar_cache_dir: &Path,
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

        let av_file = avatar_cache_dir.join(format!("{peer_id}.jpg"));
        let avatar_path = if av_file.is_file() {
            Some(av_file.to_string_lossy().into_owned())
        } else {
            None
        };

        let summary = ChatSummary {
            peer_id,
            access_hash,
            kind,
            folder_id: 1,
            title,
            username,
            avatar_path,
            member_count,
            pinned_message: None,
            pinned_message_id: None,
            draft_text: None,
            unread_count: d.unread_count,
            last_sender_prefix: sender_prefix,
            last_is_outgoing: is_out,
            last_message_preview: preview,
            last_timestamp: ts,
            deleted_count: 0,
            edited_count: 0,
            pinned: d.pinned,
            is_forum: false,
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

    let (kind, title, username, member_count, is_forum) = match peer {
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
            (kind, title, u.username().map(ToString::to_string), None, false)
        }
        Peer::Group(g) => {
            let (count, forum) = match &g.raw {
                tl::enums::Chat::Chat(c) => (Some(c.participants_count), false),
                tl::enums::Chat::Channel(c) => (c.participants_count, c.forum),
                _ => (None, false),
            };
            (
                ChatKind::Group,
                g.title().unwrap_or("Group").to_string(),
                g.username().map(ToString::to_string),
                count,
                forum,
            )
        }
        Peer::Channel(c) => (
            ChatKind::Channel,
            c.title().to_string(),
            c.username().map(ToString::to_string),
            c.raw.participants_count,
            c.raw.forum,
        ),
        Peer::Community(c) => (ChatKind::Channel, c.title().to_string(), None, None, false),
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
        avatar_path: None,
        member_count,
        pinned_message: None,
        pinned_message_id: None,
        draft_text: None,
        unread_count,
        last_sender_prefix,
        last_is_outgoing,
        last_message_preview,
        last_timestamp,
        deleted_count: 0,
        edited_count: 0,
        pinned,
        is_forum,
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

    let (reply_to_msg_id, topic_id) = match msg.reply_header() {
        Some(tl::enums::MessageReplyHeader::Header(h)) => {
            let topic = if h.forum_topic {
                h.reply_to_top_id.or(h.reply_to_msg_id)
            } else {
                None
            };
            (h.reply_to_msg_id, topic)
        }
        _ => (None, None),
    };

    let (attachment_name, attachment_size, attachment_is_image, has_remote_media) =
        extract_media_meta(msg);

    let text = msg.text().to_string();
    let entities = msg
        .fmt_entities()
        .map(|raw| entities_from_tl(&text, raw))
        .unwrap_or_default();
    let reactions = extract_reactions(msg);
    let poll = extract_poll(msg);
    let webpage = extract_webpage(msg);
    let grouped_id = msg.grouped_id();
    let forwarded_from = extract_forward_from(msg);

    StoredMessage {
        chat_id,
        msg_id: msg.id(),
        sender_name,
        sender_id: msg.sender_id().and_then(PeerId::bot_api_dialog_id),
        text,
        entities,
        reactions,
        poll,
        webpage,
        grouped_id,
        forwarded_from,
        media_badge: media_label(msg),
        attachment_path: None,
        attachment_name,
        attachment_size,
        attachment_is_image,
        has_remote_media,
        timestamp: msg.date().as_second(),
        is_outgoing: msg.outgoing(),
        reply_to_msg_id,
        topic_id,
        is_deleted: false,
        deleted_at: None,
        edit_history: Vec::new(),
    }
}

fn format_typing_action(action: &tl::enums::SendMessageAction) -> Option<&'static str> {
    match action {
        tl::enums::SendMessageAction::SendMessageCancelAction => None,
        tl::enums::SendMessageAction::SendMessageTypingAction => Some("typing..."),
        tl::enums::SendMessageAction::SendMessageRecordAudioAction => Some("recording voice..."),
        tl::enums::SendMessageAction::SendMessageRecordVideoAction
        | tl::enums::SendMessageAction::SendMessageRecordRoundAction => Some("recording video..."),
        tl::enums::SendMessageAction::SendMessageUploadPhotoAction(_) => Some("sending photo..."),
        tl::enums::SendMessageAction::SendMessageUploadVideoAction(_)
        | tl::enums::SendMessageAction::SendMessageUploadRoundAction(_) => Some("sending video..."),
        tl::enums::SendMessageAction::SendMessageUploadDocumentAction(_) => Some("sending file..."),
        tl::enums::SendMessageAction::SendMessageChooseStickerAction => Some("choosing sticker..."),
        _ => Some("typing..."),
    }
}

pub fn toggle_local_reaction(
    mut current: Vec<ReactionEntry>,
    emoji: &str,
    remove: bool,
) -> Vec<ReactionEntry> {
    // Clear previous chosen flag if switching reaction
    for r in &mut current {
        if r.chosen {
            r.chosen = false;
            r.count = (r.count - 1).max(0);
        }
    }
    if !remove {
        if let Some(existing) = current.iter_mut().find(|r| r.emoji == emoji) {
            existing.chosen = true;
            existing.count += 1;
        } else {
            current.push(ReactionEntry {
                emoji: emoji.to_string(),
                count: 1,
                chosen: true,
            });
        }
    }
    current.retain(|r| r.count > 0);
    current
}

fn reactions_from_tl(raw: &tl::enums::MessageReactions) -> Vec<ReactionEntry> {
    let tl::enums::MessageReactions::Reactions(r) = raw;
    let mut out = Vec::new();
    for rc in &r.results {
        let tl::enums::ReactionCount::Count(c) = rc;
        let emoji = match &c.reaction {
            tl::enums::Reaction::Emoji(e) => e.emoticon.clone(),
            tl::enums::Reaction::CustomEmoji(_) => "✨".to_string(),
            tl::enums::Reaction::Paid => "⭐".to_string(),
            tl::enums::Reaction::Empty => continue,
        };
        out.push(ReactionEntry {
            emoji,
            count: c.count,
            chosen: c.chosen_order.is_some(),
        });
    }
    out
}

fn extract_reactions(msg: &Message) -> Vec<ReactionEntry> {
    match &msg.raw {
        tl::enums::Message::Message(m) => m
            .reactions
            .as_ref()
            .map(reactions_from_tl)
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn text_from_twe(twe: &tl::enums::TextWithEntities) -> String {
    let tl::enums::TextWithEntities::Entities(t) = twe;
    t.text.clone()
}

fn extract_poll(msg: &Message) -> Option<PollData> {
    let Some(Media::Poll(poll)) = msg.media() else {
        return None;
    };
    let voter_map: HashMap<Vec<u8>, (i32, bool, bool)> = poll
        .raw_results
        .results
        .as_ref()
        .map(|list| {
            list.iter()
                .map(|r| {
                    let tl::enums::PollAnswerVoters::Voters(v) = r;
                    (v.option.clone(), (v.voters.unwrap_or(0), v.chosen, v.correct))
                })
                .collect()
        })
        .unwrap_or_default();

    let mut options = Vec::new();
    for ans in &poll.raw.answers {
        if let tl::enums::PollAnswer::Answer(a) = ans {
            let (voters, chosen, correct) = voter_map
                .get(&a.option)
                .copied()
                .unwrap_or((0, false, false));
            options.push(PollOptionData {
                text: text_from_twe(&a.text),
                option_bytes: a.option.clone(),
                voters,
                chosen,
                correct,
            });
        }
    }

    Some(PollData {
        poll_id: poll.raw.id,
        question: text_from_twe(&poll.raw.question),
        options,
        total_voters: poll.raw_results.total_voters.unwrap_or(0),
        closed: poll.raw.closed,
        quiz: poll.raw.quiz,
        multiple_choice: poll.raw.multiple_choice,
    })
}

fn extract_webpage(msg: &Message) -> Option<WebPagePreview> {
    let Some(Media::WebPage(wp)) = msg.media() else {
        return None;
    };
    if let tl::enums::WebPage::Page(p) = &wp.raw.webpage {
        Some(WebPagePreview {
            url: p.url.clone(),
            display_url: p.display_url.clone(),
            site_name: p.site_name.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
        })
    } else {
        None
    }
}

fn extract_forward_from(msg: &Message) -> Option<String> {
    let tl::enums::MessageFwdHeader::Header(h) = msg.forward_header()?;
    if let Some(name) = h.from_name.filter(|s| !s.is_empty()) {
        return Some(name);
    }
    if let Some(author) = h.post_author.filter(|s| !s.is_empty()) {
        return Some(author);
    }
    if let Some(peer) = h.from_id {
        return Some(match peer {
            tl::enums::Peer::User(u) => format!("User {}", u.user_id),
            tl::enums::Peer::Chat(c) => format!("Group {}", c.chat_id),
            tl::enums::Peer::Channel(c) => format!("Channel {}", c.channel_id),
        });
    }
    Some("Forwarded message".into())
}

fn extract_media_meta(msg: &Message) -> (Option<String>, Option<u64>, bool, bool) {
    let Some(media) = msg.media() else {
        return (None, None, false, false);
    };
    match media {
        Media::Photo(_) => (Some(format!("photo_{}.jpg", msg.id())), None, true, true),
        Media::Document(doc) => {
            let name = doc
                .name()
                .filter(|n| !n.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("file_{}.bin", msg.id()));
            let is_img = doc
                .mime_type()
                .is_some_and(|m| m.starts_with("image/"))
                || is_image_path(std::path::Path::new(&name));
            let size = doc.size().map(|sz| sz as u64);
            (Some(name), size, is_img, true)
        }
        Media::Sticker(s) => {
            let name = format!("sticker_{}.webp", msg.id());
            let size = s.document.size().map(|sz| sz as u64);
            (Some(name), size, true, true)
        }
        _ => (None, None, false, false),
    }
}

/// Hardened filename sanitizer blocking path traversal (`.`, `..`), path separators,
/// control chars, Unicode BiDi/RLO extension spoofing (`U+202E` etc.), and Windows reserved names.
pub fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let mut cleaned: String = raw
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{200E}'
                        | '\u{200F}'
                        | '\u{061C}'
                        | '\u{FEFF}'
                )
        })
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();

    cleaned = cleaned.trim().trim_matches('.').trim().to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return fallback.to_string();
    }

    // Prefix Windows reserved device stems (CON, PRN, AUX, NUL, COM1..9, LPT1..9)
    let stem_upper = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_reserved = matches!(
        stem_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        cleaned = format!("file_{cleaned}");
    }

    // Clamp long filenames while preserving file extension
    if cleaned.chars().count() > 160 {
        let ext = Path::new(&cleaned)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| e.len() <= 16)
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let keep = 150usize.saturating_sub(ext.chars().count());
        let prefix: String = cleaned.chars().take(keep).collect();
        cleaned = format!("{prefix}{ext}");
    }

    cleaned
}

fn media_filename_hint(msg: &Message, chat_id: i64, msg_id: i32) -> (String, bool) {
    let (name_opt, _, is_img, _) = extract_media_meta(msg);
    let fallback = format!("media_{chat_id}_{msg_id}.bin");
    let safe_name = match name_opt {
        Some(n) => sanitize_filename(&n, &fallback),
        None => fallback,
    };
    (safe_name, is_img)
}

fn media_label(msg: &Message) -> Option<String> {
    let media = msg.media()?;
    let label = match media {
        Media::Photo(_) => "[Photo]",
        Media::Document(_) => "[Document]",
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

fn input_peer_to_bot_api_id(ip: &tl::enums::InputPeer) -> Option<i64> {
    match ip {
        tl::enums::InputPeer::User(u) => PeerId::user(u.user_id).and_then(PeerId::bot_api_dialog_id),
        tl::enums::InputPeer::Chat(c) => PeerId::chat(c.chat_id).and_then(PeerId::bot_api_dialog_id),
        tl::enums::InputPeer::Channel(c) => {
            PeerId::channel(c.channel_id).and_then(PeerId::bot_api_dialog_id)
        }
        _ => None,
    }
}

async fn load_and_emit_dialog_filters(
    client: &Client,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let Ok(tl::enums::messages::DialogFilters::Filters(res)) = client
        .invoke(&tl::functions::messages::GetDialogFilters {})
        .await
    else {
        return;
    };

    let mut folders = Vec::new();
    for f in res.filters {
        match f {
            tl::enums::DialogFilter::Filter(df) => {
                let title = text_from_twe(&df.title);
                if title.is_empty() {
                    continue;
                }
                let mut include_peer_ids: Vec<i64> = df
                    .include_peers
                    .iter()
                    .filter_map(input_peer_to_bot_api_id)
                    .collect();
                for p in &df.pinned_peers {
                    if let Some(id) = input_peer_to_bot_api_id(p) {
                        if !include_peer_ids.contains(&id) {
                            include_peer_ids.push(id);
                        }
                    }
                }
                let exclude_peer_ids: Vec<i64> = df
                    .exclude_peers
                    .iter()
                    .filter_map(input_peer_to_bot_api_id)
                    .collect();
                folders.push(CustomFolder {
                    id: df.id,
                    title,
                    include_peer_ids,
                    exclude_peer_ids,
                    contacts: df.contacts,
                    non_contacts: df.non_contacts,
                    groups: df.groups,
                    broadcasts: df.broadcasts,
                    bots: df.bots,
                    exclude_archived: df.exclude_archived,
                    exclude_read: df.exclude_read,
                });
            }
            tl::enums::DialogFilter::Chatlist(cl) => {
                let title = text_from_twe(&cl.title);
                if title.is_empty() {
                    continue;
                }
                let mut include_peer_ids: Vec<i64> = cl
                    .include_peers
                    .iter()
                    .filter_map(input_peer_to_bot_api_id)
                    .collect();
                for p in &cl.pinned_peers {
                    if let Some(id) = input_peer_to_bot_api_id(p) {
                        if !include_peer_ids.contains(&id) {
                            include_peer_ids.push(id);
                        }
                    }
                }
                folders.push(CustomFolder {
                    id: cl.id,
                    title,
                    include_peer_ids,
                    exclude_peer_ids: Vec::new(),
                    contacts: false,
                    non_contacts: false,
                    groups: false,
                    broadcasts: false,
                    bots: false,
                    exclude_archived: false,
                    exclude_read: false,
                });
            }
            tl::enums::DialogFilter::Default => {}
        }
    }

    let _ = evt_tx.send(BackendEvent::DialogFiltersUpdated(folders));
    repaint_ctx.request_repaint();
}

async fn load_and_emit_forum_topics(
    client: &Client,
    chat: &ChatSummary,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let Some(peer_ref) = peer_ref_from_summary(chat) else {
        return;
    };
    let req = tl::functions::messages::GetForumTopics {
        peer: peer_ref.into(),
        q: None,
        offset_date: 0,
        offset_id: 0,
        offset_topic: 0,
        limit: 40,
    };
    let Ok(tl::enums::messages::ForumTopics::Topics(res)) = client.invoke(&req).await else {
        return;
    };
    let mut topics = Vec::new();
    for t in res.topics {
        if let tl::enums::ForumTopic::Topic(ft) = t {
            topics.push(ForumTopicEntry {
                id: ft.id,
                title: ft.title,
                unread_count: ft.unread_count,
                closed: ft.closed,
                pinned: ft.pinned,
                top_message: ft.top_message,
            });
        }
    }
    let _ = evt_tx.send(BackendEvent::ForumTopicsLoaded {
        chat_id: chat.peer_id,
        topics,
    });
    repaint_ctx.request_repaint();
}

fn user_status_text(status: &Option<tl::enums::UserStatus>) -> String {
    match status {
        Some(tl::enums::UserStatus::Online(_)) => "online".to_string(),
        Some(tl::enums::UserStatus::Recently(_)) => "last seen recently".to_string(),
        Some(tl::enums::UserStatus::LastWeek(_)) => "last seen within a week".to_string(),
        Some(tl::enums::UserStatus::LastMonth(_)) => "last seen within a month".to_string(),
        Some(tl::enums::UserStatus::Offline(o)) => {
            format!("last seen {}", crate::models::format_time_short(o.was_online as i64))
        }
        _ => "offline".to_string(),
    }
}

async fn load_and_emit_chat_info(
    client: &Client,
    chat: &ChatSummary,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let mut about = String::new();
    let mut online_count = None;
    let mut members = Vec::new();

    if chat.peer_id > 0 {
        let req = tl::functions::users::GetFullUser {
            id: tl::enums::InputUser::User(tl::types::InputUser {
                user_id: chat.peer_id,
                access_hash: chat.access_hash,
            }),
        };
        if let Ok(tl::enums::users::UserFull::Full(res)) = client.invoke(&req).await {
            let tl::enums::UserFull::Full(u) = res.full_user;
            about = u.about.unwrap_or_default();
        }
    } else if let Some(pid) = PeerId::from_bot_api_dialog_id(chat.peer_id) {
        if let Some(raw_channel_id) = chat.peer_id.checked_add(1_000_000_000_000).and_then(|v| {
            if chat.peer_id <= -1_000_000_000_000 {
                Some(-v)
            } else {
                None
            }
        }) {
            let input_channel = tl::enums::InputChannel::Channel(tl::types::InputChannel {
                channel_id: raw_channel_id,
                access_hash: chat.access_hash,
            });
            if let Ok(tl::enums::messages::ChatFull::Full(res)) = client
                .invoke(&tl::functions::channels::GetFullChannel {
                    channel: input_channel.clone(),
                })
                .await
            {
                about = res.full_chat.about();
                if let tl::enums::ChatFull::ChannelFull(cf) = res.full_chat {
                    online_count = cf.online_count;
                }
            }
            if chat.kind == ChatKind::Group {
                if let Ok(tl::enums::channels::ChannelParticipants::Participants(part_res)) = client
                    .invoke(&tl::functions::channels::GetParticipants {
                        channel: input_channel,
                        filter: tl::enums::ChannelParticipantsFilter::ChannelParticipantsRecent,
                        offset: 0,
                        limit: 50,
                        hash: 0,
                    })
                    .await
                {
                    let mut admin_ids = HashSet::new();
                    for p in &part_res.participants {
                        match p {
                            tl::enums::ChannelParticipant::Creator(c) => {
                                admin_ids.insert(c.user_id);
                            }
                            tl::enums::ChannelParticipant::Admin(a) => {
                                admin_ids.insert(a.user_id);
                            }
                            _ => {}
                        }
                    }
                    for u_enum in part_res.users {
                        if let tl::enums::User::User(u) = u_enum {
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
                            members.push(ChatMemberInfo {
                                user_id: u.id,
                                name,
                                username: u.username,
                                is_admin: admin_ids.contains(&u.id),
                                status: user_status_text(&u.status),
                            });
                        }
                    }
                }
            }
        } else if let Some(bare_chat_id) = pid.bare_id() {
            // Basic legacy chat
            if let Ok(tl::enums::messages::ChatFull::Full(res)) = client
                .invoke(&tl::functions::messages::GetFullChat {
                    chat_id: bare_chat_id,
                })
                .await
            {
                about = res.full_chat.about();
                for u_enum in res.users {
                    if let tl::enums::User::User(u) = u_enum {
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
                        members.push(ChatMemberInfo {
                            user_id: u.id,
                            name,
                            username: u.username,
                            is_admin: false,
                            status: user_status_text(&u.status),
                        });
                    }
                }
            }
        }
    }

    let _ = evt_tx.send(BackendEvent::ChatInfoLoaded(ChatInfoData {
        peer_id: chat.peer_id,
        about,
        online_count,
        members,
    }));
    repaint_ctx.request_repaint();
}

fn push_search_peers(
    users: Vec<tl::enums::User>,
    chats: Vec<tl::enums::Chat>,
    avatar_cache_dir: &Path,
    peer_infos: &mut Vec<PeerInfo>,
    seen: &mut HashSet<i64>,
    results: &mut Vec<ChatSummary>,
) {
    for u_enum in users {
        if let tl::enums::User::User(u) = u_enum {
            let Some(bot_id) = PeerId::user(u.id).and_then(PeerId::bot_api_dialog_id) else {
                continue;
            };
            peer_infos.push(PeerInfo::User {
                id: u.id,
                auth: u.access_hash.map(PeerAuth::from_hash),
                bot: Some(u.bot),
                is_self: Some(u.is_self),
            });
            if !seen.insert(bot_id) {
                continue;
            }
            let mut title = u.first_name.clone().unwrap_or_default();
            if let Some(last) = u.last_name.as_deref() {
                if !last.is_empty() {
                    if !title.is_empty() {
                        title.push(' ');
                    }
                    title.push_str(last);
                }
            }
            if title.is_empty() {
                title = u
                    .username
                    .as_ref()
                    .map(|un| format!("@{un}"))
                    .unwrap_or_else(|| format!("User {}", u.id));
            }
            let preview = u
                .username
                .as_ref()
                .map(|un| format!("@{un}"))
                .unwrap_or_else(|| user_status_text(&u.status));
            let av_file = avatar_cache_dir.join(format!("{bot_id}.jpg"));
            results.push(ChatSummary {
                peer_id: bot_id,
                access_hash: u.access_hash.unwrap_or(0),
                kind: if u.is_self {
                    ChatKind::SavedMessages
                } else {
                    ChatKind::User
                },
                title,
                username: u.username,
                avatar_path: av_file
                    .is_file()
                    .then(|| av_file.to_string_lossy().into_owned()),
                last_message_preview: preview,
                ..Default::default()
            });
        }
    }

    for c_enum in chats {
        match c_enum {
            tl::enums::Chat::Channel(c) => {
                let Some(bot_id) = PeerId::channel(c.id).and_then(PeerId::bot_api_dialog_id) else {
                    continue;
                };
                let ch_kind = if c.broadcast {
                    ChannelKind::Broadcast
                } else if c.gigagroup {
                    ChannelKind::Gigagroup
                } else {
                    ChannelKind::Megagroup
                };
                peer_infos.push(PeerInfo::Channel {
                    id: c.id,
                    auth: c.access_hash.map(PeerAuth::from_hash),
                    kind: Some(ch_kind),
                });
                if !seen.insert(bot_id) {
                    continue;
                }
                let kind = if c.broadcast {
                    ChatKind::Channel
                } else {
                    ChatKind::Group
                };
                let preview = match (&c.username, c.participants_count) {
                    (Some(un), Some(n)) => format!("@{un} · {n}"),
                    (Some(un), None) => format!("@{un}"),
                    (None, Some(n)) => format!("{n} members"),
                    _ => String::new(),
                };
                let av_file = avatar_cache_dir.join(format!("{bot_id}.jpg"));
                results.push(ChatSummary {
                    peer_id: bot_id,
                    access_hash: c.access_hash.unwrap_or(0),
                    kind,
                    title: c.title,
                    username: c.username,
                    avatar_path: av_file
                        .is_file()
                        .then(|| av_file.to_string_lossy().into_owned()),
                    member_count: c.participants_count,
                    last_message_preview: preview,
                    is_forum: c.forum,
                    ..Default::default()
                });
            }
            tl::enums::Chat::Chat(c) => {
                let Some(bot_id) = PeerId::chat(c.id).and_then(PeerId::bot_api_dialog_id) else {
                    continue;
                };
                peer_infos.push(PeerInfo::Chat { id: c.id });
                if !seen.insert(bot_id) {
                    continue;
                }
                let av_file = avatar_cache_dir.join(format!("{bot_id}.jpg"));
                results.push(ChatSummary {
                    peer_id: bot_id,
                    access_hash: 0,
                    kind: ChatKind::Group,
                    title: c.title,
                    avatar_path: av_file
                        .is_file()
                        .then(|| av_file.to_string_lossy().into_owned()),
                    member_count: Some(c.participants_count),
                    last_message_preview: format!("{} members", c.participants_count),
                    ..Default::default()
                });
            }
            _ => {}
        }
    }
}

async fn search_global_and_emit(
    client: &Client,
    session: &Arc<FileSession>,
    raw_query: &str,
    avatar_cache_dir: &Path,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() {
        let _ = evt_tx.send(BackendEvent::GlobalSearchResults {
            query: String::new(),
            results: Vec::new(),
        });
        repaint_ctx.request_repaint();
        return;
    }

    let handle_candidate = trimmed
        .trim_start_matches("https://t.me/")
        .trim_start_matches("http://t.me/")
        .trim_start_matches("t.me/")
        .trim_start_matches('@');
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    let mut peer_infos = Vec::new();

    // 1. Exact @username resolution (works even for users/channels that contacts.search skips!)
    if handle_candidate.len() >= 4
        && handle_candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        let resolve_req = tl::functions::contacts::ResolveUsername {
            username: handle_candidate.to_string(),
            referer: None,
        };
        if let Ok(tl::enums::contacts::ResolvedPeer::Peer(res)) =
            client.invoke(&resolve_req).await
        {
            push_search_peers(
                res.users,
                res.chats,
                avatar_cache_dir,
                &mut peer_infos,
                &mut seen,
                &mut results,
            );
        }
    }

    // 2. Fuzzy Telegram global search (users, bots, public groups & channels)
    let search_q = trimmed.trim_start_matches('@').to_string();
    if search_q.chars().count() >= 2 {
        let req = tl::functions::contacts::Search {
            broadcasts: false,
            bots: false,
            q: search_q,
            limit: 20,
        };
        if let Ok(tl::enums::contacts::Found::Found(found)) = client.invoke(&req).await {
            push_search_peers(
                found.users,
                found.chats,
                avatar_cache_dir,
                &mut peer_infos,
                &mut seen,
                &mut results,
            );
        }
    }

    if !peer_infos.is_empty() {
        let _ = session.cache_peers(peer_infos).await;
    }

    let _ = evt_tx.send(BackendEvent::GlobalSearchResults {
        query: raw_query.to_string(),
        results,
    });
    repaint_ctx.request_repaint();
}

async fn load_and_emit_my_profile(
    client: &Client,
    session: &Arc<FileSession>,
    avatar_cache_dir: &Path,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    let dc_id = session.home_dc_id().unwrap_or(2);
    let mut profile = MyProfileData {
        dc_id,
        ..Default::default()
    };

    if let Ok(me) = client.get_me().await {
        let uid = me.id().bot_api_dialog_id().unwrap_or(0);
        profile.user_id = uid;
        if let tl::enums::User::User(u) = &me.raw {
            profile.first_name = u.first_name.clone().unwrap_or_default();
            profile.last_name = u.last_name.clone().unwrap_or_default();
            profile.username = u.username.clone().unwrap_or_default();
            if let Some(p) = &u.phone {
                profile.phone = if p.starts_with('+') {
                    p.clone()
                } else {
                    format!("+{p}")
                };
            }
        }
        // Download real circular self avatar!
        let peer = Peer::User(me);
        let dest = avatar_cache_dir.join(format!("self_{uid}.jpg"));
        if let Ok(Some(chat_photo)) = peer.photo(false).await {
            let _ = std::fs::create_dir_all(avatar_cache_dir);
            if client.download_media(&chat_photo, &dest).await.is_ok() && dest.is_file() {
                profile.avatar_path = Some(dest.to_string_lossy().into_owned());
            }
        } else if dest.is_file() {
            profile.avatar_path = Some(dest.to_string_lossy().into_owned());
        }
    }

    if let Ok(tl::enums::users::UserFull::Full(res)) = client
        .invoke(&tl::functions::users::GetFullUser {
            id: tl::enums::InputUser::UserSelf,
        })
        .await
    {
        let tl::enums::UserFull::Full(full) = res.full_user;
        profile.bio = full.about.unwrap_or_default();
        for u_enum in res.users {
            if let tl::enums::User::User(u) = u_enum {
                if u.is_self {
                    profile.user_id = u.id;
                    profile.first_name = u.first_name.unwrap_or_default();
                    profile.last_name = u.last_name.unwrap_or_default();
                    profile.username = u.username.unwrap_or_default();
                    if let Some(p) = u.phone {
                        profile.phone = if p.starts_with('+') {
                            p
                        } else {
                            format!("+{p}")
                        };
                    }
                    break;
                }
            }
        }
    }

    let full_name = profile.full_name();
    let _ = evt_tx.send(BackendEvent::AuthChanged(AuthStage::Authorized {
        user_name: if full_name.is_empty() {
            "Telegram User".into()
        } else {
            full_name
        },
        username: (!profile.username.is_empty()).then(|| profile.username.clone()),
        phone: (!profile.phone.is_empty()).then(|| profile.phone.clone()),
        user_id: profile.user_id,
        dc_id: profile.dc_id,
    }));
    let _ = evt_tx.send(BackendEvent::MyProfileLoaded(profile));
    repaint_ctx.request_repaint();
}

async fn load_and_emit_authorizations(
    client: &Client,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    repaint_ctx: &egui::Context,
) {
    match client
        .invoke(&tl::functions::account::GetAuthorizations {})
        .await
    {
        Ok(tl::enums::account::Authorizations::Authorizations(auths)) => {
            let mut entries: Vec<ActiveSessionEntry> = auths
                .authorizations
                .into_iter()
                .map(|a| {
                    let tl::enums::Authorization::Authorization(item) = a;
                    ActiveSessionEntry {
                        hash: item.hash,
                        current: item.current,
                        official_app: item.official_app,
                        device_model: item.device_model,
                        platform: item.platform,
                        system_version: item.system_version,
                        app_name: item.app_name,
                        app_version: item.app_version,
                        date_created: item.date_created as i64,
                        date_active: item.date_active as i64,
                        ip: item.ip,
                        country: item.country,
                        region: item.region,
                    }
                })
                .collect();
            entries.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| b.date_active.cmp(&a.date_active)));
            let _ = evt_tx.send(BackendEvent::ActiveSessionsLoaded(entries));
            repaint_ctx.request_repaint();
        }
        Err(err) => {
            let _ = evt_tx.send(BackendEvent::Error(format!(
                "Failed to load active sessions: {err}"
            )));
            repaint_ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn filename_sanitizer_blocks_rlo_traversal_and_reserved_names() {
        // Unicode Right-to-Left Override (RLO) spoofing attack: "photo_\u{202E}gpj.exe"
        let spoofed = "photo_\u{202E}gpj.exe";
        let clean = sanitize_filename(spoofed, "fallback.bin");
        assert!(!clean.contains('\u{202E}'));
        assert_eq!(clean, "photo_gpj.exe");

        assert_eq!(sanitize_filename("../../evil.sh", "fb.bin"), "_.._evil.sh");
        assert_eq!(sanitize_filename("..", "fb.bin"), "fb.bin");
        assert_eq!(sanitize_filename("...", "fb.bin"), "fb.bin");
        assert_eq!(sanitize_filename("CON.txt", "fb.bin"), "file_CON.txt");
        assert_eq!(sanitize_filename("nul", "fb.bin"), "file_nul");
    }
}
