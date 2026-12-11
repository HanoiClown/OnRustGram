#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod demo;
mod models;
mod session;
mod storage;
mod telegram;
mod ui;

use std::path::PathBuf;

use directories::ProjectDirs;

use crate::storage::ArchiveStore;
use crate::ui::AyuGramApp;

fn resolve_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("com", "ayugramrs", "AyuGramRS") {
        proj.data_local_dir().to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(".ayugram_rs_data")
    }
}

fn main() -> eframe::Result<()> {
    let data_dir = resolve_data_dir();
    let db_path = data_dir.join("ayugram_archive.redb");
    let store = ArchiveStore::open(&db_path).expect("failed to initialize local redb archive");

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start Tokio async runtime");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AyuGram RS — Privacy Telegram Client (Rust)")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([880.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "AyuGram RS",
        native_options,
        Box::new(move |cc| Ok(Box::new(AyuGramApp::new(cc, runtime, store, data_dir)))),
    )
}
