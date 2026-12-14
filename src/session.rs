use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, RwLock};

use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto::{
    decrypt_bytes, encrypt_bytes, is_encrypted_blob, write_private_file,
};

#[derive(Debug, Serialize, Deserialize)]
struct PersistedSession {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<(PeerId, PeerInfo)>,
    updates_state: UpdatesState,
}

impl PersistedSession {
    fn from_session_data(data: &SessionData) -> Self {
        Self {
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peer_infos: data
                .peer_infos
                .iter()
                .map(|(k, v)| (*k, v.clone()))
                .collect(),
            updates_state: data.updates_state.clone(),
        }
    }

    fn into_session_data(self) -> SessionData {
        let mut defaults = SessionData::default();
        defaults.home_dc = self.home_dc;
        for opt in self.dc_options {
            defaults.dc_options.insert(opt.id, opt);
        }
        defaults.peer_infos = self.peer_infos.into_iter().collect::<HashMap<_, _>>();
        defaults.updates_state = self.updates_state;
        defaults
    }
}

#[derive(Debug)]
pub enum FileSessionError {
    Poisoned,
    Io(String),
}

impl fmt::Display for FileSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Poisoned => write!(f, "session mutex poisoned"),
            Self::Io(msg) => write!(f, "session storage error: {msg}"),
        }
    }
}

impl std::error::Error for FileSessionError {}

/// Pure-Rust persistent Telegram MTProto session backed by atomic 0600 file writes.
/// When a local passcode key is configured, the session is decrypted strictly in RAM on load
/// and re-encrypted with ChaCha20-Poly1305 on every save — never leaving plaintext auth keys on disk.
pub struct FileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
    crypto_key: RwLock<Option<[u8; 32]>>,
}

impl Drop for FileSession {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.crypto_key.write() {
            if let Some(ref mut k) = *guard {
                k.zeroize();
            }
            *guard = None;
        }
    }
}

impl FileSession {
    pub fn load_or_create(path: impl AsRef<Path>) -> Self {
        Self::load_or_create_with_key(path, None)
    }

    pub fn load_or_create_with_key(path: impl AsRef<Path>, key: Option<[u8; 32]>) -> Self {
        let path = path.as_ref().to_path_buf();
        let data = fs::read(&path)
            .ok()
            .and_then(|raw| {
                let mut plain = if is_encrypted_blob(&raw) {
                    let k = key.as_ref()?;
                    decrypt_bytes(&raw, k).ok()?
                } else {
                    raw
                };
                let parsed = serde_json::from_slice::<PersistedSession>(&plain)
                    .ok()
                    .map(PersistedSession::into_session_data);
                plain.zeroize();
                parsed
            })
            .unwrap_or_default();

        Self {
            path,
            data: Mutex::new(data),
            crypto_key: RwLock::new(key),
        }
    }

    /// Updates the in-memory session encryption key and immediately re-persists the session file
    /// (encrypted when `Some(key)`, or plaintext when passcode is disabled).
    pub fn set_crypto_key(&self, key: Option<[u8; 32]>) -> Result<(), FileSessionError> {
        {
            let mut guard = self
                .crypto_key
                .write()
                .map_err(|_| FileSessionError::Poisoned)?;
            if let Some(ref mut old) = *guard {
                old.zeroize();
            }
            *guard = key;
        }
        let data = self.lock()?;
        if self.path.is_file() || data.dc_options.values().any(|d| d.auth_key.is_some()) {
            self.persist(&data)?;
        }
        Ok(())
    }

    pub fn has_saved_auth(&self) -> bool {
        self.data
            .lock()
            .map(|d| {
                let has_key = d
                    .dc_options
                    .get(&d.home_dc)
                    .and_then(|dc| dc.auth_key)
                    .is_some();
                let has_self = d
                    .peer_infos
                    .values()
                    .any(|p| matches!(p, PeerInfo::User { is_self: Some(true), .. }));
                has_key && has_self
            })
            .unwrap_or(false)
    }

    pub fn clear(&self) -> Result<(), FileSessionError> {
        let mut guard = self.lock()?;
        *guard = SessionData::default();
        let _ = fs::remove_file(&self.path);
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, SessionData>, FileSessionError> {
        self.data.lock().map_err(|_| FileSessionError::Poisoned)
    }

    fn persist(&self, data: &SessionData) -> Result<(), FileSessionError> {
        let payload = PersistedSession::from_session_data(data);
        let mut bytes =
            serde_json::to_vec(&payload).map_err(|e| FileSessionError::Io(e.to_string()))?;

        let key_opt = self
            .crypto_key
            .read()
            .map_err(|_| FileSessionError::Poisoned)?
            .to_owned();

        let write_res = if let Some(mut key) = key_opt {
            let enc_res = encrypt_bytes(&bytes, &key);
            key.zeroize();
            bytes.zeroize();
            let enc = enc_res.map_err(|e| FileSessionError::Io(e.to_string()))?;
            write_private_file(&self.path, &enc)
        } else {
            let r = write_private_file(&self.path, &bytes);
            bytes.zeroize();
            r
        };

        write_res.map_err(|e| FileSessionError::Io(e.to_string()))
    }
}

impl Session for FileSession {
    type Error = FileSessionError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.lock()?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            data.home_dc = dc_id;
            self.persist(&data)
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.lock()?.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            let mut data = self.lock()?;
            data.dc_options.insert(dc_option.id, dc_option);
            self.persist(&data)
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { Ok(self.lock()?.peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            data.peer_infos
                .entry(peer.id())
                .or_insert_with(|| peer.clone())
                .extend_info(&peer);
            self.persist(&data)
        })
    }

    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            for peer in peers {
                data.peer_infos
                    .entry(peer.id())
                    .or_insert_with(|| peer.clone())
                    .extend_info(&peer);
            }
            self.persist(&data)
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.lock()?.updates_state.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            match update {
                UpdateState::All(updates_state) => {
                    data.updates_state = updates_state;
                }
                UpdateState::Primary { pts, date, seq } => {
                    data.updates_state.pts = pts;
                    data.updates_state.date = date;
                    data.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => {
                    data.updates_state.qts = qts;
                }
                UpdateState::Channel { id, pts } => {
                    data.updates_state.channels.retain(|c| c.id != id);
                    data.updates_state.channels.push(ChannelState { id, pts });
                }
            }
            self.persist(&data)
        })
    }
}
