use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::models::{
    AppConfig, ChatKind, ChatSummary, EditRevision, PollData, ReactionEntry, StoredMessage,
    now_unix,
};

const CONFIG_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("config");
const CHATS_TABLE: TableDefinition<i64, &[u8]> = TableDefinition::new("chats");
const MESSAGES_TABLE: TableDefinition<(i64, i32), &[u8]> = TableDefinition::new("messages");

#[derive(Clone, Debug)]
pub struct ArchiveStore {
    db: Arc<Database>,
}

impl ArchiveStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            crate::crypto::ensure_private_dir(parent)
                .context("failed to create archive directory")?;
        }
        let db = Database::create(path).context("failed to open redb archive database")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }

        // Ensure all tables exist up front so read transactions never fail with TableDoesNotExist.
        let write_txn = db.begin_write()?;
        {
            let _ = write_txn.open_table(CONFIG_TABLE)?;
            let _ = write_txn.open_table(CHATS_TABLE)?;
            let _ = write_txn.open_table(MESSAGES_TABLE)?;
        }
        write_txn.commit()?;

        Ok(Self { db: Arc::new(db) })
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(CONFIG_TABLE)?;
        if let Some(guard) = table.get("app_config")? {
            let cfg: AppConfig = serde_json::from_slice(guard.value())?;
            Ok(cfg)
        } else {
            Ok(AppConfig::default())
        }
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<()> {
        let bytes = serde_json::to_vec(config)?;
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CONFIG_TABLE)?;
            table.insert("app_config", bytes.as_slice())?;
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn upsert_chat(&self, mut chat: ChatSummary) -> Result<ChatSummary> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            if let Some(existing_bytes) = table.get(chat.peer_id)? {
                if let Ok(existing) = serde_json::from_slice::<ChatSummary>(existing_bytes.value())
                {
                    chat.deleted_count = chat.deleted_count.max(existing.deleted_count);
                    chat.edited_count = chat.edited_count.max(existing.edited_count);
                    if chat.last_message_preview.is_empty() {
                        chat.last_message_preview = existing.last_message_preview;
                    }
                    if chat.last_timestamp == 0 {
                        chat.last_timestamp = existing.last_timestamp;
                    }
                    if chat.member_count.is_none() {
                        chat.member_count = existing.member_count;
                    }
                    if chat.pinned_message.is_none() {
                        chat.pinned_message = existing.pinned_message;
                    }
                    if chat.pinned_message_id.is_none() {
                        chat.pinned_message_id = existing.pinned_message_id;
                    }
                    if chat.draft_text.is_none() {
                        chat.draft_text = existing.draft_text;
                    }
                    if chat.avatar_path.is_none() {
                        chat.avatar_path = existing.avatar_path;
                    }
                }
            }
            let bytes = serde_json::to_vec(&chat)?;
            table.insert(chat.peer_id, bytes.as_slice())?;
        }
        write_txn.commit()?;
        Ok(chat)
    }

    pub fn list_chats(&self) -> Result<Vec<ChatSummary>> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(CHATS_TABLE)?;
        let mut chats = Vec::new();
        for entry in table.iter()? {
            let (_k, v) = entry?;
            if let Ok(chat) = serde_json::from_slice::<ChatSummary>(v.value()) {
                chats.push(chat);
            }
        }
        chats.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.last_timestamp.cmp(&a.last_timestamp))
                .then_with(|| a.title.cmp(&b.title))
        });
        Ok(chats)
    }

    /// Insert or update a message while preserving Anti-Delete state and Edit History.
    ///
    /// If a message with `(chat_id, msg_id)` already exists and its text changed,
    /// the previous text is appended to `edit_history` when `save_edit_history` is true.
    pub fn upsert_message(
        &self,
        mut incoming: StoredMessage,
        save_edit_history: bool,
    ) -> Result<(StoredMessage, bool)> {
        let mut recorded_new_edit = false;
        let write_txn = self.db.begin_write()?;
        {
            let mut msg_table = write_txn.open_table(MESSAGES_TABLE)?;
            let key = (incoming.chat_id, incoming.msg_id);
            let existing = msg_table
                .get(key)?
                .and_then(|g| serde_json::from_slice::<StoredMessage>(g.value()).ok());

            if let Some(prev) = existing {
                // Preserve deletion markers and historical revisions across re-fetches.
                incoming.is_deleted = prev.is_deleted || incoming.is_deleted;
                incoming.deleted_at = prev.deleted_at.or(incoming.deleted_at);
                let mut history = prev.edit_history;

                let text_unchanged = incoming.text == prev.text;
                if save_edit_history
                    && !prev.text.is_empty()
                    && !incoming.text.is_empty()
                    && !text_unchanged
                {
                    let duplicate_last = history
                        .last()
                        .is_some_and(|rev| rev.previous_text == prev.text);
                    if !duplicate_last {
                        history.push(EditRevision {
                            previous_text: prev.text,
                            edited_at: now_unix(),
                        });
                        recorded_new_edit = true;
                    }
                }
                incoming.edit_history = history;

                // Keep prior sender name and local attachment metadata if update omitted them.
                if incoming.sender_name.is_empty() {
                    incoming.sender_name = prev.sender_name;
                }
                if incoming.attachment_path.is_none() {
                    incoming.attachment_path = prev.attachment_path;
                    incoming.attachment_is_image = incoming.attachment_is_image || prev.attachment_is_image;
                }
                if incoming.attachment_name.is_none() {
                    incoming.attachment_name = prev.attachment_name;
                }
                if incoming.attachment_size.is_none() {
                    incoming.attachment_size = prev.attachment_size;
                }
                if incoming.entities.is_empty() && text_unchanged {
                    incoming.entities = prev.entities;
                }
                if incoming.reactions.is_empty() {
                    incoming.reactions = prev.reactions;
                }
                if incoming.poll.is_none() {
                    incoming.poll = prev.poll;
                }
                if incoming.webpage.is_none() {
                    incoming.webpage = prev.webpage;
                }
                if incoming.grouped_id.is_none() {
                    incoming.grouped_id = prev.grouped_id;
                }
                if incoming.forwarded_from.is_none() {
                    incoming.forwarded_from = prev.forwarded_from;
                }
            }

            let bytes = serde_json::to_vec(&incoming)?;
            msg_table.insert(key, bytes.as_slice())?;

            // Keep chat preview and edited counters in sync.
            let mut chat_table = write_txn.open_table(CHATS_TABLE)?;
            let existing_chat = chat_table
                .get(incoming.chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing_chat {
                if incoming.timestamp >= chat.last_timestamp {
                    chat.last_timestamp = incoming.timestamp;
                    chat.last_message_preview = if !incoming.text.is_empty() {
                        incoming.text.clone()
                    } else {
                        incoming
                            .media_badge
                            .clone()
                            .unwrap_or_else(|| "[Message]".to_string())
                    };
                }
                if recorded_new_edit {
                    chat.edited_count = chat.edited_count.saturating_add(1);
                }
                let chat_bytes = serde_json::to_vec(&chat)?;
                chat_table.insert(chat.peer_id, chat_bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok((incoming, recorded_new_edit))
    }

    /// Anti-Delete handler: when Telegram emits `DeleteMessages` / `DeleteChannelMessages`,
    /// keep the messages intact in local storage and mark them with a deletion timestamp.
    ///
    /// Returns the list of affected chat IDs so the UI can refresh them.
    pub fn mark_messages_deleted(
        &self,
        channel_peer_id: Option<i64>,
        msg_ids: &[i32],
        save_deleted: bool,
    ) -> Result<Vec<i64>> {
        if msg_ids.is_empty() {
            return Ok(Vec::new());
        }
        let target_ids: HashSet<i32> = msg_ids.iter().copied().collect();
        let deleted_ts = now_unix();
        let mut affected_chats: HashSet<i64> = HashSet::new();

        let write_txn = self.db.begin_write()?;
        {
            let mut msg_table = write_txn.open_table(MESSAGES_TABLE)?;
            let mut keys_to_update: Vec<(i64, i32, StoredMessage)> = Vec::new();

            if let Some(chat_id) = channel_peer_id {
                for &msg_id in msg_ids {
                    if let Some(guard) = msg_table.get((chat_id, msg_id))? {
                        if let Ok(msg) = serde_json::from_slice::<StoredMessage>(guard.value()) {
                            keys_to_update.push((chat_id, msg_id, msg));
                        }
                    }
                }
            } else {
                // Private chats and legacy basic groups share a single account-wide message ID counter.
                let chat_table = write_txn.open_table(CHATS_TABLE)?;
                let mut channel_ids = HashSet::new();
                for entry in chat_table.iter()? {
                    let (k, v) = entry?;
                    if let Ok(c) = serde_json::from_slice::<ChatSummary>(v.value()) {
                        if c.kind == ChatKind::Channel {
                            channel_ids.insert(k.value());
                        }
                    }
                }
                for entry in msg_table.iter()? {
                    let (k, v) = entry?;
                    let (chat_id, msg_id) = k.value();
                    if !channel_ids.contains(&chat_id) && target_ids.contains(&msg_id) {
                        if let Ok(msg) = serde_json::from_slice::<StoredMessage>(v.value()) {
                            keys_to_update.push((chat_id, msg_id, msg));
                        }
                    }
                }
            }

            let mut newly_deleted_per_chat: Vec<i64> = Vec::new();
            for (chat_id, msg_id, mut msg) in keys_to_update {
                affected_chats.insert(chat_id);
                if save_deleted {
                    if !msg.is_deleted {
                        msg.is_deleted = true;
                        msg.deleted_at = Some(deleted_ts);
                        newly_deleted_per_chat.push(chat_id);
                    }
                    let bytes = serde_json::to_vec(&msg)?;
                    msg_table.insert((chat_id, msg_id), bytes.as_slice())?;
                } else {
                    msg_table.remove((chat_id, msg_id))?;
                }
            }

            if save_deleted && !newly_deleted_per_chat.is_empty() {
                let mut chat_table = write_txn.open_table(CHATS_TABLE)?;
                for chat_id in newly_deleted_per_chat {
                    let existing = chat_table
                        .get(chat_id)?
                        .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
                    if let Some(mut chat) = existing {
                        chat.deleted_count = chat.deleted_count.saturating_add(1);
                        let bytes = serde_json::to_vec(&chat)?;
                        chat_table.insert(chat_id, bytes.as_slice())?;
                    }
                }
            }
        }
        write_txn.commit()?;

        Ok(affected_chats.into_iter().collect())
    }

    pub fn get_messages(&self, chat_id: i64) -> Result<Vec<StoredMessage>> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(MESSAGES_TABLE)?;
        let mut messages = Vec::new();
        for entry in table.range((chat_id, i32::MIN)..=(chat_id, i32::MAX))? {
            let (_k, v) = entry?;
            if let Ok(msg) = serde_json::from_slice::<StoredMessage>(v.value()) {
                messages.push(msg);
            }
        }
        messages.sort_by(|a, b| {
            a.timestamp
                .cmp(&b.timestamp)
                .then_with(|| a.msg_id.cmp(&b.msg_id))
        });
        Ok(messages)
    }

    pub fn set_chat_folder(&self, chat_id: i64, folder_id: i32) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            let existing = table
                .get(chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing {
                chat.folder_id = folder_id;
                let bytes = serde_json::to_vec(&chat)?;
                table.insert(chat_id, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn set_chat_pinned_message_with_id(
        &self,
        chat_id: i64,
        pinned_id: Option<i32>,
        pinned: Option<String>,
    ) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            let existing = table
                .get(chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing {
                chat.pinned_message = pinned;
                if pinned_id.is_some() {
                    chat.pinned_message_id = pinned_id;
                }
                let bytes = serde_json::to_vec(&chat)?;
                table.insert(chat_id, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn set_chat_draft(&self, chat_id: i64, draft: Option<String>) -> Result<()> {
        let cleaned = draft.and_then(|d| if d.trim().is_empty() { None } else { Some(d) });
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            let existing = table
                .get(chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing {
                if chat.draft_text != cleaned {
                    chat.draft_text = cleaned;
                    let bytes = serde_json::to_vec(&chat)?;
                    table.insert(chat_id, bytes.as_slice())?;
                }
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn update_message_reactions(
        &self,
        chat_id: i64,
        msg_id: i32,
        reactions: Vec<ReactionEntry>,
    ) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(MESSAGES_TABLE)?;
            let key = (chat_id, msg_id);
            let existing = table
                .get(key)?
                .and_then(|g| serde_json::from_slice::<StoredMessage>(g.value()).ok());
            if let Some(mut msg) = existing {
                msg.reactions = reactions;
                let bytes = serde_json::to_vec(&msg)?;
                table.insert(key, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn update_message_poll(&self, chat_id: i64, msg_id: i32, poll: PollData) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(MESSAGES_TABLE)?;
            let key = (chat_id, msg_id);
            let existing = table
                .get(key)?
                .and_then(|g| serde_json::from_slice::<StoredMessage>(g.value()).ok());
            if let Some(mut msg) = existing {
                msg.poll = Some(poll);
                let bytes = serde_json::to_vec(&msg)?;
                table.insert(key, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    /// Global Forensic Feed: every locally preserved deleted or edited message across all chats,
    /// sorted newest event first.
    pub fn list_forensic_messages(&self) -> Result<Vec<(i64, String, StoredMessage)>> {
        let read_txn = self.db.begin_read()?;
        let chat_table = read_txn.open_table(CHATS_TABLE)?;
        let mut titles = std::collections::HashMap::<i64, String>::new();
        for entry in chat_table.iter()? {
            let (k, v) = entry?;
            if let Ok(c) = serde_json::from_slice::<ChatSummary>(v.value()) {
                titles.insert(k.value(), c.title);
            }
        }

        let msg_table = read_txn.open_table(MESSAGES_TABLE)?;
        let mut items = Vec::new();
        for entry in msg_table.iter()? {
            let (_k, v) = entry?;
            if let Ok(msg) = serde_json::from_slice::<StoredMessage>(v.value()) {
                if msg.is_deleted || !msg.edit_history.is_empty() {
                    let title = titles
                        .get(&msg.chat_id)
                        .cloned()
                        .unwrap_or_else(|| format!("Chat {}", msg.chat_id));
                    items.push((msg.chat_id, title, msg));
                }
            }
        }
        items.sort_by(|a, b| {
            let ta = a
                .2
                .deleted_at
                .or_else(|| a.2.edit_history.last().map(|r| r.edited_at))
                .unwrap_or(a.2.timestamp);
            let tb = b
                .2
                .deleted_at
                .or_else(|| b.2.edit_history.last().map(|r| r.edited_at))
                .unwrap_or(b.2.timestamp);
            tb.cmp(&ta)
        });
        Ok(items)
    }

    pub fn set_chat_avatar(&self, chat_id: i64, avatar_path: String) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            let existing = table
                .get(chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing {
                chat.avatar_path = Some(avatar_path);
                let bytes = serde_json::to_vec(&chat)?;
                table.insert(chat_id, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    /// Removes seeded offline demo sandbox chats and their messages when signing into a real
    /// Telegram account so only real chats appear.
    pub fn purge_demo_sandbox(&self) -> Result<usize> {
        let mut removed = 0usize;
        let write_txn = self.db.begin_write()?;
        {
            let mut chat_table = write_txn.open_table(CHATS_TABLE)?;
            let mut msg_table = write_txn.open_table(MESSAGES_TABLE)?;
            for &demo_id in crate::models::DEMO_PEER_IDS {
                if chat_table.remove(demo_id)?.is_some() {
                    removed += 1;
                }
                let mut keys_to_remove = Vec::new();
                for entry in msg_table.range((demo_id, i32::MIN)..=(demo_id, i32::MAX))? {
                    let (k, _) = entry?;
                    keys_to_remove.push(k.value());
                }
                for key in keys_to_remove {
                    let _ = msg_table.remove(key)?;
                }
            }
        }
        write_txn.commit()?;
        Ok(removed)
    }

    pub fn update_message_attachment(
        &self,
        chat_id: i64,
        msg_id: i32,
        path: String,
        name: String,
        size: Option<u64>,
        is_image: bool,
    ) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(MESSAGES_TABLE)?;
            let key = (chat_id, msg_id);
            let existing = table
                .get(key)?
                .and_then(|g| serde_json::from_slice::<StoredMessage>(g.value()).ok());
            if let Some(mut msg) = existing {
                msg.attachment_path = Some(path);
                msg.attachment_name = Some(name);
                msg.attachment_size = size;
                msg.attachment_is_image = is_image;
                msg.has_remote_media = false;
                let bytes = serde_json::to_vec(&msg)?;
                table.insert(key, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn clear_unread(&self, chat_id: i64) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(CHATS_TABLE)?;
            let existing = table
                .get(chat_id)?
                .and_then(|g| serde_json::from_slice::<ChatSummary>(g.value()).ok());
            if let Some(mut chat) = existing {
                chat.unread_count = 0;
                let bytes = serde_json::to_vec(&chat)?;
                table.insert(chat_id, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }

    pub fn export_chat_json(&self, chat_id: i64, out_path: impl AsRef<Path>) -> Result<usize> {
        let messages = self.get_messages(chat_id)?;
        let count = messages.len();
        let json = serde_json::to_string_pretty(&messages)?;
        fs::write(out_path, json)?;
        Ok(count)
    }

    pub fn stats(&self) -> Result<(usize, usize, usize)> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(MESSAGES_TABLE)?;
        let mut total = 0usize;
        let mut deleted = 0usize;
        let mut edited = 0usize;
        for entry in table.iter()? {
            let (_k, v) = entry?;
            if let Ok(msg) = serde_json::from_slice::<StoredMessage>(v.value()) {
                total += 1;
                if msg.is_deleted {
                    deleted += 1;
                }
                if !msg.edit_history.is_empty() {
                    edited += 1;
                }
            }
        }
        Ok((total, deleted, edited))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("ayugram_rs_test_{name}_{nanos}.redb"))
    }

    #[test]
    fn anti_delete_preserves_messages_and_updates_chat_counter() {
        let path = temp_db_path("antidelete");
        let store = ArchiveStore::open(&path).unwrap();

        let chat = ChatSummary {
            peer_id: 42,
            access_hash: 0,
            kind: ChatKind::User,
            title: "Alice".into(),
            username: Some("alice".into()),
            unread_count: 1,
            last_message_preview: "secret".into(),
            last_timestamp: 1000,
            ..Default::default()
        };
        store.upsert_chat(chat).unwrap();

        let msg = StoredMessage {
            chat_id: 42,
            msg_id: 7,
            sender_name: "Alice".into(),
            sender_id: Some(42),
            text: "Do not delete this!".into(),
            timestamp: 1000,
            ..Default::default()
        };
        store.upsert_message(msg, true).unwrap();

        let affected = store.mark_messages_deleted(None, &[7], true).unwrap();
        assert_eq!(affected, vec![42]);

        let msgs = store.get_messages(42).unwrap();
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].is_deleted);
        assert!(msgs[0].deleted_at.is_some());
        assert_eq!(msgs[0].text, "Do not delete this!");

        let chats = store.list_chats().unwrap();
        assert_eq!(chats[0].deleted_count, 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn edit_history_records_multiple_revisions() {
        let path = temp_db_path("edithistory");
        let store = ArchiveStore::open(&path).unwrap();

        let base = StoredMessage {
            chat_id: 100,
            msg_id: 1,
            sender_name: "Bob".into(),
            sender_id: Some(100),
            text: "Original text".into(),
            timestamp: 500,
            ..Default::default()
        };
        let (_, edited0) = store.upsert_message(base.clone(), true).unwrap();
        assert!(!edited0);

        let mut rev1 = base.clone();
        rev1.text = "Edited once".into();
        let (saved1, edited1) = store.upsert_message(rev1, true).unwrap();
        assert!(edited1);
        assert_eq!(saved1.edit_history.len(), 1);
        assert_eq!(saved1.edit_history[0].previous_text, "Original text");

        let mut rev2 = base;
        rev2.text = "Edited twice".into();
        let (saved2, edited2) = store.upsert_message(rev2, true).unwrap();
        assert!(edited2);
        assert_eq!(saved2.edit_history.len(), 2);
        assert_eq!(saved2.edit_history[0].previous_text, "Original text");
        assert_eq!(saved2.edit_history[1].previous_text, "Edited once");
        assert_eq!(saved2.text, "Edited twice");

        let _ = fs::remove_file(path);
    }

    #[test]
    fn config_roundtrip_persists_ghost_settings() {
        let path = temp_db_path("config");
        let store = ArchiveStore::open(&path).unwrap();

        let mut cfg = AppConfig::default();
        cfg.api_id = "12345".into();
        cfg.ghost.dont_read_messages = false;
        cfg.ghost.save_deleted_messages = true;
        store.save_config(&cfg).unwrap();

        let loaded = store.load_config().unwrap();
        assert_eq!(loaded.api_id, "12345");
        assert!(!loaded.ghost.dont_read_messages);
        assert!(loaded.ghost.save_deleted_messages);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn archive_folder_roundtrip_moves_chat_between_main_and_archive() {
        let path = temp_db_path("archive_folder");
        let store = ArchiveStore::open(&path).unwrap();

        let chat = ChatSummary {
            peer_id: -100_123_456,
            kind: ChatKind::Group,
            folder_id: 0,
            title: "Dev Group".into(),
            member_count: Some(28),
            pinned_message: Some("Welcome!".into()),
            ..Default::default()
        };
        store.upsert_chat(chat).unwrap();

        store.set_chat_folder(-100_123_456, 1).unwrap();
        let archived = store.list_chats().unwrap();
        assert_eq!(archived[0].folder_id, 1);
        assert!(archived[0].is_archived());

        store.set_chat_folder(-100_123_456, 0).unwrap();
        let restored = store.list_chats().unwrap();
        assert_eq!(restored[0].folder_id, 0);
        assert!(!restored[0].is_archived());

        let _ = fs::remove_file(path);
    }

    #[test]
    fn resolved_api_credentials_uses_defaults_and_custom_override() {
        let mut cfg = AppConfig::default();
        let (id, hash, is_custom) = cfg.resolved_api_credentials();
        assert_eq!(id, crate::models::DEFAULT_OPEN_SOURCE_API_ID);
        assert_eq!(hash, crate::models::DEFAULT_OPEN_SOURCE_API_HASH);
        assert!(!is_custom);

        cfg.api_id = "24680".into();
        cfg.api_hash = "abcdef1234567890abcdef1234567890".into();
        let (id2, hash2, is_custom2) = cfg.resolved_api_credentials();
        assert_eq!(id2, 24680);
        assert_eq!(hash2, "abcdef1234567890abcdef1234567890");
        assert!(is_custom2);
    }

    #[test]
    fn attachment_metadata_persists_across_message_updates() {
        let path = temp_db_path("attachments");
        let store = ArchiveStore::open(&path).unwrap();

        let msg = StoredMessage {
            chat_id: 55,
            msg_id: 10,
            sender_name: "You".into(),
            text: "Check this report".into(),
            media_badge: Some("[Document]".into()),
            attachment_path: Some("C:\\tmp\\report.pdf".into()),
            attachment_name: Some("report.pdf".into()),
            attachment_size: Some(48_120),
            attachment_is_image: false,
            timestamp: 2000,
            is_outgoing: true,
            ..Default::default()
        };
        store.upsert_message(msg, true).unwrap();

        // Simulate a later text edit that doesn't re-specify local attachment path
        let edit = StoredMessage {
            chat_id: 55,
            msg_id: 10,
            sender_name: "You".into(),
            text: "Check this updated report".into(),
            timestamp: 2000,
            is_outgoing: true,
            ..Default::default()
        };
        store.upsert_message(edit, true).unwrap();

        let loaded = store.get_messages(55).unwrap();
        assert_eq!(loaded[0].attachment_name.as_deref(), Some("report.pdf"));
        assert_eq!(loaded[0].attachment_size, Some(48_120));
        assert_eq!(loaded[0].edit_history.len(), 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn purge_demo_sandbox_removes_only_demo_chats() {
        let path = temp_db_path("purge_demo");
        let store = ArchiveStore::open(&path).unwrap();

        let demo_chat = ChatSummary {
            peer_id: 900_001,
            title: "Alex Mercer".into(),
            ..Default::default()
        };
        let real_chat = ChatSummary {
            peer_id: 514_883_319,
            title: "Real Friend".into(),
            ..Default::default()
        };
        store.upsert_chat(demo_chat).unwrap();
        store.upsert_chat(real_chat).unwrap();

        let removed = store.purge_demo_sandbox().unwrap();
        assert_eq!(removed, 1);

        let remaining = store.list_chats().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].peer_id, 514_883_319);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn drafts_reactions_and_forensic_feed_work_together() {
        let path = temp_db_path("phase_b_features");
        let store = ArchiveStore::open(&path).unwrap();

        let chat = ChatSummary {
            peer_id: 777,
            title: "Forensic Chat".into(),
            ..Default::default()
        };
        store.upsert_chat(chat).unwrap();
        store.set_chat_draft(777, Some("Unsent draft".into())).unwrap();
        assert_eq!(
            store.list_chats().unwrap()[0].draft_text.as_deref(),
            Some("Unsent draft")
        );

        let msg = StoredMessage {
            chat_id: 777,
            msg_id: 1,
            sender_name: "Alice".into(),
            text: "First version".into(),
            timestamp: 1000,
            ..Default::default()
        };
        store.upsert_message(msg.clone(), true).unwrap();

        let mut edited = msg;
        edited.text = "Second version".into();
        store.upsert_message(edited, true).unwrap();

        store
            .update_message_reactions(
                777,
                1,
                vec![ReactionEntry {
                    emoji: "🔥".into(),
                    count: 3,
                    chosen: true,
                }],
            )
            .unwrap();

        let loaded = store.get_messages(777).unwrap();
        assert_eq!(loaded[0].reactions.len(), 1);
        assert_eq!(loaded[0].reactions[0].count, 3);

        let feed = store.list_forensic_messages().unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].1, "Forensic Chat");
        assert_eq!(feed[0].2.edit_history.len(), 1);

        let _ = fs::remove_file(path);
    }

    #[test]
    fn proxy_url_and_custom_folder_matching() {
        let mut proxy = crate::models::ProxyConfig::default();
        assert_eq!(proxy.to_socks5_url(), None);
        proxy.enabled = true;
        proxy.host = "127.0.0.1".into();
        proxy.port = 9050;
        assert_eq!(
            proxy.to_socks5_url().as_deref(),
            Some("socks5://127.0.0.1:9050")
        );
        proxy.username = "alice".into();
        proxy.password = "secret".into();
        assert_eq!(
            proxy.to_socks5_url().as_deref(),
            Some("socks5://alice:secret@127.0.0.1:9050")
        );

        let folder = crate::models::CustomFolder {
            id: 2,
            title: "Work".into(),
            include_peer_ids: vec![101],
            exclude_peer_ids: vec![202],
            contacts: false,
            non_contacts: false,
            groups: true,
            broadcasts: false,
            bots: false,
            exclude_archived: true,
            exclude_read: false,
        };
        let included_user = ChatSummary {
            peer_id: 101,
            kind: ChatKind::User,
            ..Default::default()
        };
        let excluded_group = ChatSummary {
            peer_id: 202,
            kind: ChatKind::Group,
            ..Default::default()
        };
        let normal_group = ChatSummary {
            peer_id: 303,
            kind: ChatKind::Group,
            ..Default::default()
        };
        assert!(folder.matches_chat(&included_user));
        assert!(!folder.matches_chat(&excluded_group));
        assert!(folder.matches_chat(&normal_group));
    }
}
