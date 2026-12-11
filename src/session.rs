use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};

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

/// Pure-Rust persistent Telegram MTProto session backed by atomic JSON file writes.
/// Stores datacenter options, permanent auth keys, cached peers, and update state
/// with zero C/SQLite build dependencies.
pub struct FileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
}

impl FileSession {
    pub fn load_or_create(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let data = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<PersistedSession>(&bytes).ok())
            .map(PersistedSession::into_session_data)
            .unwrap_or_default();

        Self {
            path,
            data: Mutex::new(data),
        }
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
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| FileSessionError::Io(e.to_string()))?;
        }
        let payload = PersistedSession::from_session_data(data);
        let bytes =
            serde_json::to_vec(&payload).map_err(|e| FileSessionError::Io(e.to_string()))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, bytes).map_err(|e| FileSessionError::Io(e.to_string()))?;
        fs::rename(&tmp, &self.path).map_err(|e| FileSessionError::Io(e.to_string()))?;
        Ok(())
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
