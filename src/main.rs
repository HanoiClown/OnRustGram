#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod autostart;
mod crypto;
mod demo;
mod i18n;
mod icons;
mod models;
mod richtext;
mod session;
mod storage;
mod telegram;
mod tray;
mod ui;

use std::path::PathBuf;

use directories::ProjectDirs;

use crate::storage::ArchiveStore;
use crate::ui::OnRustGramApp;

fn resolve_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("org", "onrustgram", "OnRustGram") {
        proj.data_local_dir().to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".onrustgram_data")
    }
}

fn main() -> eframe::Result<()> {
    let data_dir = resolve_data_dir();
    let db_path = data_dir.join("onrustgram_archive.redb");
    let wake_path = data_dir.join("wake.signal");
    let store = match ArchiveStore::open(&db_path) {
        Ok(store) => {
            let _ = std::fs::remove_file(&wake_path);
            store
        }
        Err(err) => {
            let msg = format!("{err:#}");
            let is_locked = msg.to_lowercase().contains("already open")
                || msg.to_lowercase().contains("lock")
                || msg.to_lowercase().contains("used by another process");
            let _ = std::fs::create_dir_all(&data_dir);
            if is_locked {
                // An instance is already running (e.g. minimized in Windows System Tray).
                // Signal it to unhide and focus its window cleanly!
                let _ = std::fs::write(&wake_path, b"show");
                return Ok(());
            }
            let _ = std::fs::write(data_dir.join("startup_error.log"), &msg);
            panic!("failed to initialize local redb archive: {msg}");
        }
    };

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start Tokio async runtime");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OnRustGram")
            .with_decorations(false)
            .with_resizable(true)
            .with_visible(true)
            .with_icon(app_icon::viewport_icon_data())
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([840.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "OnRustGram",
        native_options,
        Box::new(move |cc| Ok(Box::new(OnRustGramApp::new(cc, runtime, store, data_dir)))),
    )
}
