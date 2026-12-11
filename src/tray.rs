use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::app_icon::generate_rgba_icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ToggleGhost,
    LockApp,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    pending: Arc<Mutex<Vec<TrayAction>>>,
}

impl TrayController {
    pub fn try_new(ctx: egui::Context, data_dir: PathBuf) -> Option<Self> {
        let menu = Menu::new();
        let item_show = MenuItem::new("Show OnRustGram", true, None);
        let item_ghost = MenuItem::new("Toggle Ghost Mode", true, None);
        let item_lock = MenuItem::new("Lock OnRustGram", true, None);
        let item_quit = MenuItem::new("Quit OnRustGram", true, None);

        let id_show = item_show.id().clone();
        let id_ghost = item_ghost.id().clone();
        let id_lock = item_lock.id().clone();
        let id_quit = item_quit.id().clone();

        let _ = menu.append(&item_show);
        let _ = menu.append(&item_ghost);
        let _ = menu.append(&item_lock);
        let _ = menu.append(&item_quit);

        let rgba = generate_rgba_icon(32);
        let icon = tray_icon::Icon::from_rgba(rgba, 32, 32).ok()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("OnRustGram — Pure Rust Telegram Client")
            .with_icon(icon)
            .build()
            .ok()?;

        let pending = Arc::new(Mutex::new(Vec::new()));
        let pending_bg = Arc::clone(&pending);
        let wake_signal_path = data_dir.join("wake.signal");

        // Background watcher wakes the hidden eframe window immediately on tray click,
        // menu selection, or single-instance relaunch signal!
        std::thread::spawn(move || {
            loop {
                let mut wake_show = false;
                let mut had_any = false;

                if wake_signal_path.exists() {
                    let _ = std::fs::remove_file(&wake_signal_path);
                    had_any = true;
                    wake_show = true;
                    if let Ok(mut q) = pending_bg.lock() {
                        q.push(TrayAction::ShowWindow);
                    }
                }

                while let Ok(evt) = MenuEvent::receiver().try_recv() {
                    had_any = true;
                    let act = if evt.id == id_show {
                        wake_show = true;
                        Some(TrayAction::ShowWindow)
                    } else if evt.id == id_ghost {
                        Some(TrayAction::ToggleGhost)
                    } else if evt.id == id_lock {
                        wake_show = true;
                        Some(TrayAction::LockApp)
                    } else if evt.id == id_quit {
                        wake_show = true;
                        Some(TrayAction::Quit)
                    } else {
                        None
                    };
                    if let Some(a) = act {
                        if let Ok(mut q) = pending_bg.lock() {
                            q.push(a);
                        }
                    }
                }

                while let Ok(evt) = TrayIconEvent::receiver().try_recv() {
                    let is_restore = matches!(
                        evt,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        }
                    );
                    if is_restore {
                        had_any = true;
                        wake_show = true;
                        if let Ok(mut q) = pending_bg.lock() {
                            q.push(TrayAction::ShowWindow);
                        }
                    }
                }

                if wake_show {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                if had_any {
                    ctx.request_repaint();
                }

                std::thread::sleep(Duration::from_millis(80));
            }
        });

        Some(Self {
            _tray: tray,
            pending,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        if let Ok(mut q) = self.pending.lock() {
            std::mem::take(&mut *q)
        } else {
            Vec::new()
        }
    }
}

/// Dispatches a non-blocking native OS desktop toast notification.
pub fn send_desktop_notification(title: String, body: String) {
    std::thread::spawn(move || {
        let _ = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .appname("OnRustGram")
            .show();
    });
}
